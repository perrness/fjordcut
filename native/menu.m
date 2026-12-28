#import "FC.h"

// Keep the application menu that winit creates. Send editor commands to
// the same event loop as shortcuts and text editing. All calls are on main.
extern void fc_menu_command(const char *command);

@interface FCMenuTarget : NSObject <NSMenuItemValidation>
@property(nonatomic, weak) NSWindow *window;
@property(nonatomic) NSMutableArray<NSMenuItem *> *groups;
@property(nonatomic) NSMenuItem *updates;
@property(nonatomic) uint64_t flags;
@end

static FCMenuTarget *menus;

static SEL PanelAction(NSString *key) {
    if ([key isEqual:@"copy"]) return @selector(copy:);
    if ([key isEqual:@"cut"]) return @selector(cut:);
    if ([key isEqual:@"paste"]) return @selector(paste:);
    if ([key isEqual:@"all"]) return @selector(selectAll:);
    if ([key isEqual:@"undo"]) return @selector(undo:);
    if ([key isEqual:@"redo"]) return @selector(redo:);
    return NULL;
}

@implementation FCMenuTarget
- (BOOL)validateMenuItem:(NSMenuItem *)item {
    if (!self.window) return NO;
    if (NSApp.modalWindow || (NSApp.keyWindow && NSApp.keyWindow != self.window)) {
        SEL action = PanelAction(item.representedObject);
        return action && [NSApp targetForAction:action] != nil;
    }
    return !item.tag || (self.flags & (uint64_t)item.tag);
}

- (void)selectCommand:(NSMenuItem *)item {
    NSString *key = item.representedObject;
    // File panels have their own text responders.
    if (NSApp.modalWindow || (NSApp.keyWindow && NSApp.keyWindow != self.window)) {
        SEL action = PanelAction(key);
        if (action) [NSApp sendAction:action to:nil from:item];
        return;
    }
    if ([key isEqual:@"close"]) {
        [self.window performClose:nil];
    } else {
        fc_menu_command(key.UTF8String);
    }
}
@end

void fc_menu_window(NSWindow *window) {
    menus = [FCMenuTarget new];
    menus.window = window;
    menus.groups = [NSMutableArray array];
}

void fc_menus(const char *description, uint64_t flags) {
    @autoreleasepool {
        menus.flags = flags;
        NSMenu *bar = NSApp.mainMenu;
        if (!menus || !bar.numberOfItems || !description) return;
        NSArray *groups = [NSJSONSerialization JSONObjectWithData:[NSData dataWithBytes:description length:strlen(description)] options:0 error:nil];
        if (!groups) return;
        for (NSMenuItem *g in menus.groups) [bar removeItem:g];
        [menus.groups removeAllObjects];
        NSMenu *app = [bar itemAtIndex:0].submenu;
        if (!menus.updates) {
            menus.updates = [app insertItemWithTitle:@"" action:@selector(selectCommand:)
                keyEquivalent:@"" atIndex:MIN(1, app.numberOfItems)];
            menus.updates.target = menus;
            menus.updates.representedObject = @"updates";
            menus.updates.tag = 1; // IDLE in ui/menus.rs
        }
        menus.updates.title = FCText("Se etter oppdateringer…","Check for Updates…");
        // Route Quit through windowShouldClose as well. This protects an
        // in-flight export and unsaved work just like the red close button.
        for (NSMenuItem *item in app.itemArray) {
            if (item.action == @selector(terminate:) || [item.representedObject isEqual:@"close"]) {
                item.title = FCText("Avslutt Fjordcut","Quit Fjordcut");
                item.target = menus;
                item.action = @selector(selectCommand:);
                item.representedObject = @"close";
            }
            if (item.action == @selector(orderFrontStandardAboutPanel:))
                item.title = FCText("Om Fjordcut","About Fjordcut");
            if (item.action == @selector(hide:))
                item.title = FCText("Skjul Fjordcut","Hide Fjordcut");
            if (item.action == @selector(hideOtherApplications:))
                item.title = FCText("Skjul andre","Hide Others");
            if (item.action == @selector(unhideAllApplications:))
                item.title = FCText("Vis alle","Show All");
        }
        for (NSArray *group in groups) {
            NSMenuItem *top = [[NSMenuItem alloc] initWithTitle:group[0] action:nil keyEquivalent:@""];
            NSMenu *list = [[NSMenu alloc] initWithTitle:group[0]];
            for (NSArray *row in group[1]) {
                if (!row.count) {
                    [list addItem:NSMenuItem.separatorItem];
                    continue;
                }
                NSMenuItem *item = [[NSMenuItem alloc] initWithTitle:row[0]
                    action:@selector(selectCommand:) keyEquivalent:row[2]];
                item.target = menus;
                item.representedObject = row[1];
                item.tag = [row[3] integerValue];
                NSUInteger extra = [row[4] unsignedIntegerValue];
                item.keyEquivalentModifierMask = NSEventModifierFlagCommand |
                    ((extra&1) ? NSEventModifierFlagShift : 0) |
                    ((extra&2) ? NSEventModifierFlagOption : 0);
                [list addItem:item];
            }
            top.submenu = list;
            [bar addItem:top];
            [menus.groups addObject:top];
        }
    }
}

// Access only on the Paste command, including when using the Edit menu.
char *fc_paste_text(void) {
    @autoreleasepool {
        NSString *s = [NSPasteboard.generalPasteboard stringForType:NSPasteboardTypeString];
        return s ? Answer(s) : NULL;
    }
}

#ifdef FC_UI_TEST
bool fc_choose_menu(const char *verb) {
    if ([String(verb) isEqual:@"quit"]) {
        NSMenu *app = [NSApp.mainMenu itemAtIndex:0].submenu;
        for (NSMenuItem *item in app.itemArray) {
            if ([item.representedObject isEqual:@"close"] && [item.keyEquivalent isEqual:@"q"]) {
                dispatch_async(dispatch_get_main_queue(), ^{
                    [app performActionForItemAtIndex:[app indexOfItem:item]];
                });
                return YES;
            }
        }
        return NO;
    }
    if ([String(verb) hasPrefix:@"cmd-"]) {
        NSString *key = [String(verb) substringFromIndex:4];
        NSEvent *event = [NSEvent keyEventWithType:NSEventTypeKeyDown
            location:NSZeroPoint modifierFlags:NSEventModifierFlagCommand timestamp:0
            windowNumber:menus.window.windowNumber context:nil characters:key
            charactersIgnoringModifiers:key isARepeat:NO keyCode:0];
        return [NSApp.mainMenu performKeyEquivalent:event];
    }
    for (NSMenuItem *group in NSApp.mainMenu.itemArray) {
        NSMenu *list = group.submenu;
        [list update];
        for (NSMenuItem *item in list.itemArray) {
            if ([item.representedObject isEqual:String(verb)] && item.enabled) {
                [list performActionForItemAtIndex:[list indexOfItem:item]];
                return YES;
            }
        }
    }
    return NO;
}
#endif
