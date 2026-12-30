//! The row stack and the flat overlay list both run from back to front.
//! Keep each row contiguous so both compositors see the same order,
//! including when a row contains several cuts.
use crate::{language::tr, model::*};
use anyhow::{Context, Result, ensure};
use std::collections::{HashMap, HashSet};

fn locked() -> &'static str {
    tr("Lås opp laget først", "Unlock the layer first")
}

fn unknown() -> &'static str {
    tr("Ukjent lag", "Unknown layer")
}

fn check_name(name: &str) -> Result<()> {
    ensure!(
        name.chars().count() <= 48 && !name.chars().any(char::is_control),
        tr(
            "Bruk én linje på opptil 48 tegn",
            "Use one line of up to 48 characters"
        )
    );
    Ok(())
}

impl Layer {
    fn new(id: Id, text: bool) -> Self {
        Self {
            id,
            name: String::new(),
            locked: false,
            hidden: false,
            text,
        }
    }
}

impl Project {
    pub(crate) fn default_layers() -> Vec<Layer> {
        vec![Layer::new(1, false)]
    }

    /// Older documents only saved the paint order. Consecutive titles
    /// (including a transcript) share a row. Give overlapping media separate
    /// rows, without shuffling a single pair of items in the old edit.
    pub(crate) fn restore_legacy_layers(&mut self) {
        if !self.layers.is_empty() || self.overlays.iter().any(|o| o.layer_id != 0) {
            return;
        }
        let mut id = 0;
        let mut end = 0;
        let mut previous = None;
        for o in &mut self.overlays {
            let text = o.text.is_some();
            if previous != Some(text) || (!text && o.at_ms < end) {
                id += 1;
                self.layers.push(Layer::new(id, text));
            }
            o.layer_id = id;
            previous = Some(text);
            end = o.at_ms.saturating_add(o.duration_ms);
        }
        if self.layers.iter().all(|l| l.text) {
            self.layers.insert(0, Layer::new(id + 1, false));
        }
    }

    pub(crate) fn validate_layers(&self) -> Result<()> {
        ensure!(self.max_deleted_layer_id < u64::MAX / 2, unknown());
        let mut order = HashMap::new();
        for (index, layer) in self.layers.iter().enumerate() {
            ensure!(
                (1..u64::MAX / 2).contains(&layer.id) && order.insert(layer.id, index).is_none(),
                tr(
                    "Ugyldig eller duplisert lag-ID",
                    "Invalid or duplicate layer ID"
                )
            );
            check_name(&layer.name)?;
        }
        let mut last = 0;
        for o in &self.overlays {
            let index = *order.get(&o.layer_id).context(unknown())?;
            ensure!(
                index >= last,
                tr("Ugyldig lagrekkefølge", "Invalid layer order")
            );
            last = index;
        }
        Ok(())
    }

    pub fn layer(&self, id: Id) -> Result<&Layer> {
        self.layers.iter().find(|l| l.id == id).context(unknown())
    }

    pub fn item_locked(&self, id: Id) -> bool {
        self.layers.iter().any(|l| l.locked)
            && self
                .overlays
                .iter()
                .find(|o| o.id == id)
                .is_some_and(|o| self.layer(o.layer_id).is_ok_and(|l| l.locked))
    }

    pub(crate) fn locked_layers(&self) -> HashSet<Id> {
        self.layers
            .iter()
            .filter(|l| l.locked)
            .map(|l| l.id)
            .collect()
    }

    pub(crate) fn hidden_layers(&self) -> HashSet<Id> {
        self.layers
            .iter()
            .filter(|l| l.hidden)
            .map(|l| l.id)
            .collect()
    }

    pub(crate) fn visible_overlays(&self) -> impl Iterator<Item = &Overlay> {
        let hidden = self.hidden_layers();
        self.overlays
            .iter()
            .filter(move |o| !hidden.contains(&o.layer_id))
    }

    pub(crate) fn check_selection(&self, ids: &HashSet<Id>) -> Result<()> {
        let layers = self.locked_layers();
        ensure!(
            !self
                .overlays
                .iter()
                .any(|o| layers.contains(&o.layer_id) && ids.contains(&o.id)),
            locked()
        );
        Ok(())
    }

    pub(crate) fn check_unlocked(&self, id: Id) -> Result<()> {
        ensure!(!self.item_locked(id), locked());
        Ok(())
    }

    pub(crate) fn next_layer_id(&self) -> Id {
        self.layers
            .iter()
            .map(|l| l.id)
            .fold(self.max_deleted_layer_id, Id::max)
            + 1
    }

    pub(crate) fn new_layer(&mut self, text: bool) -> Id {
        let id = self.next_layer_id();
        self.layers.push(Layer::new(id, text));
        id
    }

    pub fn add_layer(&mut self) -> Id {
        self.new_layer(false)
    }

    pub fn add_overlay_to(
        &mut self,
        layer_id: Id,
        media: Option<Id>,
        text: Option<String>,
        at_ms: Ms,
        duration_ms: Ms,
    ) -> Result<Id> {
        self.editable_layer(layer_id)?;
        let id = self.push_overlay(layer_id, media, text, at_ms, duration_ms);
        if self.layers.last().is_some_and(|l| l.id != layer_id) {
            self.sort_layers();
        }
        Ok(id)
    }

    /// Copy a complete group in its original paint order. A transcript can
    /// contain thousands of items, even when it occupies just one row.
    pub(crate) fn copy_overlays(
        &mut self,
        items: impl IntoIterator<Item = Overlay>,
        layer_id: Id,
    ) -> Result<Vec<Id>> {
        self.editable_layer(layer_id)?;
        let mut ids = Vec::new();
        for mut item in items {
            item.layer_id = layer_id;
            item.id = self.id();
            ids.push(item.id);
            self.overlays.push(item);
        }
        if self.layers.last().is_some_and(|l| l.id != layer_id) {
            self.sort_layers();
        }
        Ok(ids)
    }

    // Untargeted inserts still draw in front, as in the original editor.
    pub(crate) fn insertion_layer(&mut self, text: bool, at: Ms, duration: Ms) -> Id {
        if let Some(layer) = self.layers.last()
            && layer.text == text
            && !layer.locked
            && !layer.hidden
            && (text
                || !self
                    .overlays
                    .iter()
                    .rev()
                    .take_while(|o| o.layer_id == layer.id)
                    .any(|o| o.at_ms < at.saturating_add(duration) && at < o.at_ms + o.duration_ms))
        {
            return layer.id;
        }
        // A title may have been added before the first image. Reuse the
        // untouched starter row rather than leaving an extra blank one.
        if !text
            && let Some(first) = self.layers.first()
            && !first.text
            && !first.locked
            && !first.hidden
            && first.name.is_empty()
            && self.layers[1..].iter().all(|l| l.text)
            && !self.overlays.iter().any(|o| o.layer_id == first.id)
        {
            let id = first.id;
            self.layers.rotate_left(1);
            return id;
        }
        self.new_layer(text)
    }

    pub(crate) fn editable_layer(&mut self, id: Id) -> Result<&mut Layer> {
        let layer = self
            .layers
            .iter_mut()
            .find(|l| l.id == id)
            .context(unknown())?;
        ensure!(!layer.locked, locked());
        Ok(layer)
    }

    pub fn lock_layer(&mut self, id: Id, locked: bool) -> Result<()> {
        self.layers
            .iter_mut()
            .find(|l| l.id == id)
            .context(unknown())?
            .locked = locked;
        Ok(())
    }

    pub fn hide_layer(&mut self, id: Id, hidden: bool) -> Result<()> {
        self.editable_layer(id)?.hidden = hidden;
        Ok(())
    }

    pub fn rename_layer(&mut self, id: Id, name: &str) -> Result<()> {
        let name = name.trim();
        check_name(name)?;
        self.editable_layer(id)?.name = name.into();
        Ok(())
    }

    pub fn remove_layer(&mut self, id: Id) -> Result<()> {
        self.editable_layer(id)?;
        self.max_deleted_layer_id = self.max_deleted_layer_id.max(id);
        self.overlays.retain(|o| o.layer_id != id);
        self.layers.retain(|l| l.id != id);
        Ok(())
    }

    fn sort_layers(&mut self) {
        let order: HashMap<_, _> = self
            .layers
            .iter()
            .enumerate()
            .map(|(i, l)| (l.id, i))
            .collect();
        self.overlays.sort_by_key(|o| order[&o.layer_id]);
    }

    /// Move the complete row to its final zero-based position, counting
    /// from the back. The header uses the reverse order on screen.
    pub fn move_layer(&mut self, id: Id, index: usize) -> Result<()> {
        let from = self
            .layers
            .iter()
            .position(|l| l.id == id)
            .context(unknown())?;
        ensure!(!self.layers[from].locked, locked());
        ensure!(index < self.layers.len(), unknown());
        let layer = self.layers.remove(from);
        self.layers.insert(index, layer);
        self.sort_layers();
        Ok(())
    }

    pub fn move_to_layer(&mut self, item: Id, layer_id: Id) -> Result<()> {
        self.check_unlocked(item)?;
        self.editable_layer(layer_id)?;
        let o = self
            .overlays
            .iter_mut()
            .find(|o| o.id == item)
            .context(tr("Ukjent overlegg", "Unknown overlay"))?;
        o.layer_id = layer_id;
        self.sort_layers();
        Ok(())
    }

    /// Preserve the inspector and MCP's single-item paint-index operation.
    pub fn reorder_overlay(&mut self, id: Id, index: usize) -> Result<()> {
        let from = self
            .overlays
            .iter()
            .position(|o| o.id == id)
            .context(tr("Ukjent overlegg", "Unknown overlay"))?;
        self.check_unlocked(id)?;
        let destination = self.overlays.get(index).context(unknown())?.layer_id;
        let source = self.overlays[from].layer_id;
        // At a group boundary the destination is just a neighbour. Keep the
        // moving item out of its neighbour's visibility and lock settings.
        let forward = from < index;
        let neighbour = if forward {
            self.overlays.get(index + 1)
        } else {
            index.checked_sub(1).and_then(|i| self.overlays.get(i))
        };
        if source != destination && neighbour.is_none_or(|o| o.layer_id != destination) {
            let to = self
                .layers
                .iter()
                .position(|l| l.id == destination)
                .context(unknown())?;
            if !self
                .overlays
                .iter()
                .any(|o| o.layer_id == source && o.id != id)
            {
                return self.move_layer(source, to);
            }
            let hidden = self.layer(source)?.hidden;
            let row = self.new_layer(self.overlays[from].text.is_some());
            self.hide_layer(row, hidden)?;
            self.overlays[from].layer_id = row;
            return self.move_layer(row, to + usize::from(forward));
        }
        // An explicit index inside a row must join that row.
        ensure!(
            self.layer(source)?.hidden == self.layer(destination)?.hidden,
            tr("Vis begge lagene først", "Show both layers first")
        );
        self.editable_layer(destination)?;
        let mut o = self.overlays.remove(from);
        o.layer_id = destination;
        self.overlays.insert(index, o);
        Ok(())
    }
}
