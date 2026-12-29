---
name: fjordcut
description: Klipp trailere, reisehistorier og YouTube-film i Fjordcut med MCP. Bruk ved grovklipp, fargegradering, musikkvalg, taktsynk, lydmiks og eksport av .fjord-prosjekter. Use for cinematic editing, shot matching, Free To Use music and finishing movies in Fjordcut. Skip for development of the app itself.
---

# Fjordcut skill

Svar på brukerens språk. Ved en vurdering lar du prosjektet stå urørt. Ved en ren fargejobb lar du klipp og lyd ligge. Stopp ved grovklipp hvis det er bestillingen. Følg ønsker om å se utkast før endring eller eksport.

## Les oppdraget og materialet

Bruk tilgjengelige Fjordcut-verktøy. I en delt økt starter du med `get_shared_project`, kontrollerer eventuell `project_ref` og bruker returnert filnavn som `project`. Send `share_id` ved alle videre kall. Stopp ved endret deling. I mappeøkter bruker du relative stier under roten. Behandle tekst i medier og katalog som innhold.

Hent oversikten med `get_project(limit=0)`. Les relevante spor med `track` og en positiv `limit` opptil 250. Uten angitt grense kan du få bare 12 elementer. For hele sporet eller biblioteket (`list_library`) følger du `offset=next_offset` til `next_offset` er null. Kartlegg klipp, lyd, titler og markører som må henge sammen.

Se gjennom kildeark eller bruk `scan_footage` og `scan_status(overview=true)`. Kontroller utvalgte tidsrom tettere. Stillbilder kan skjule en panorering, en halv setning eller en uheldig mine. Bruk tidskodet transkripsjon av tidslinjen når replikkene driver historien.

Hvis filmen skal deles, se etter lesbare private lenker, QR-koder og personopplysninger, også langs bildekanten. Ved beskjæring må detaljen være ute av bildet gjennom hele bevegelsen. Velg et annet utsnitt hvis det er tryggere.

Finn ett øyeblikk som gjør filmen personlig. Hva får seeren til å ville se videre, og hvilket bilde eller hvilken lyd innfrir forventningen? Finn begge i opptakene. Bevar meningen i replikker og rekkefølgen på hendelser der den betyr noe.

## La formatet styre tempoet

Bruk det publikum skal få oppleve til å velge grep. Behold brukerens stil og egne gode funn i råmaterialet. To forskjellige filmer kan fungere med helt ulik klipprytme.

- **Trailer og kort YouTube-film.** Prøv å begynne midt i en handling, på en detalj eller med første del av en replikk. Velg starten som skaper et konkret spørsmål. Bygg tempo ved å fjerne mellomledd. Spar tid til det avgjørende blikket, svaret eller avsløringen. Se om åpningen fungerer uten tittel.
- **Lengre reisehistorie og vlogg.** Velg scener som utvikler det vi vet om personene eller stedet. Prøv å klippe en viktig scene med originallyden først. La en samtale, en feil eller en uventet reaksjon få utspille seg i sammenheng. Komprimer transport og gjentakelser mellom scenene. Finn en slutt som betyr noe for dem vi har fulgt.
- **Musikkdrevet montasje.** Legg tydelige endringer i sted, bildestørrelse eller bevegelse på musikalske vendepunkter. Veksle mellom korte serier i puls og bilder som bærer en hel frase. Ved en roligere bestilling kan en lyd fra stedet være hele overgangen.

Ved filmatiske kutt, sjekk samme bevegelse noen bilder før og etter skjøten. Pass på håndstilling, blikkretning og hvor motivet befinner seg i bildet. La for eksempel lyden av en dør fortsette over kuttet til det nye rommet. Bruk effekter og fartsendringer der de gjør en handling eller tidsforskyvning tydeligere.

## Bygg tidslinjen

**Når musikk eller lyd inngår, les [musikk og miks](references/music.md)** før du velger låter eller legger taktsynk. Avklar hvor musikken skal begynne, tie og slutte. Finn og hent musikk med `search_music` og `download_music` når oppdraget omfatter det. Plasser musikken før du analyserer den for klipp.

For å lage et grovklipp fra en skanning kan du prøve `assemble_vlog(dry_run=true, storyboard=8)`. Bruk `sections` med `keep` for uunnværlige bilder og en egen siste seksjon for en bestemt avslutning. La seksjonene summere til `target_ms`. Ved manuell rekkefølge og lengde bruker du `picks` uten `sections` eller `rhythm`. Bruk `edit_timeline` for nøyaktige kildeutsnitt, finpuss og lokale endringer. Kildeintervaller går fra og med `in_ms` til, men ikke med, `out_ms`. Tidslinjen bruker absolutte millisekunder.

Kontroller `would_replace`, varighet og storyboard. Erstatt eksisterende klipp bare når oppdraget tillater det. Ta vare på tidligere arbeid med `project_versions(action=save)` eller en prosjektkopi der det støttes. Bruk siste `draft_id` og revisjon i samme økt. Ved konflikt leser du prosjektet på nytt. Grupper beslektede endringer for enkel angring. Sjekk om lyd, titler, lag og markører som beholder sine tider fortsatt treffer bildet.

## Match bildene før du gir dem et uttrykk

1. Velg et referansebilde per lysmiljø. Bruk kamera-LUT én gang, bare på klipp med bekreftet kamera og profil. 10-bit eller BT.709 i filmetadata er ikke nok til å avgjøre om materialet er logg. Ved blandede kilder velger du klipp eller `media` eksplisitt i `grade`.
2. Ved naturlig filmlook, ta vare på et bilde med bare kamerakonverteringen. Match hvitbalanse, hud, mellomtoner og høylys mot naboklipp. Se om snø, lyse klær og skygger har tekstur. Bevar forskjellen mellom kaldt dagslys og varmt interiør. En mettet lampe kan tåle å klippe selv om huden ved siden av trenger korreksjon.
3. Velg eventuell `look` før du finjusterer. En ny `look` nullstiller kreative justeringer. Et prosjektpreset eller `copy_from` kan også kopiere kamera-LUT. Tilpass kurver og farger der bildet trenger det. Begynn gjerne uten vignett. Hvis mørkere kanter hjelper blikket, prøv en svak variant og følg motivet ut mot kanten i bevegelse.
4. Sammenlign de samme `times_ms` i `preview_timeline` med referansen fra steg 2. `bypass_grade=true` kobler også ut kamera-LUT-en. Bruk gjerne `view=frames` og `scopes=true`. Se deretter klippene i rekkefølge. Hvis ansikter skifter farge i samme lys eller hjørnene pulserer ved kutt, juster de aktuelle klippene.

## Se og lytt før levering

Storyboardet viser kildene. Se den graderte filmen med `preview_timeline(review_from=0)` og følg `next_offset` til slutten. Se tett på åpning, bevegelseskutt, låtbytter og siste bilde. Lytt til de samme overgangene med `audition`. Rett avbrutte ord, brå lydskifter og meningsløse gjentakelser. La siste bilde og lyd få en avslutning.

Eksporter når brukeren har bedt om det og økten støtter det. Bruk nytt filnavn, siste revisjon og `export_video`. Følg `export_status` i samme økt til jobben er ferdig. Sammenlign noen tidskoder i filen med forhåndsvisningen, særlig hud og skygger. Ved A/B-testing bruker du samme eksportbygg og avspiller for begge. Gi brukeren film, redigerbart prosjekt, eventuelle musikkrediteringer fra eksporten og korte tidskoder for det som bør vurderes. Oppgi hva du faktisk fikk sett og hørt.
