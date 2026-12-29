# Musikk og miks i Fjordcut

## Finn lyden filmen trenger

Se et par scener før du velger musikk. Velg én funksjon for hver låt, for eksempel å bygge forventning før en avsløring eller gi rom til en samtale. La stedets lyd få plass. Hvis brukeren har valgt låt, versjon eller tidspunkt, behold det. Bruk klarert lokal musikk fra `list_library` når det passer. I en mappeøkt kan du importere lokale lydfiler med `import_media(paths=...)`.

Når du skal finne musikk på nett, sjekk `get_project(limit=0).music_catalog` og tilgjengelige verktøy. I en delt Desktop-økt må brukeren ha aktivert musikksøk og nedlasting ved deling. Hvis katalogen mangler, bruk tilgjengelige lokale spor eller oppgi hva som mangler. En ren forespørsel om forslag krever ingen nedlasting eller endring.

Skal du fortsette på et prosjekt med katalogmusikk i et eldre bygg, sjekk at det støtter kreditering før du lagrer. Hvis du er usikker, prøv lagring på en kopi og åpne den igjen i et bygg med katalogstøtte. Sjekk at artist, tittel og kildelenke er bevart. Deaktivert musikksøk i en delt økt sier ingenting om lagringsformatet.

1. Søk med `search_music(query="orchestral", limit=8)`. Bruk korte, generelle engelske sjanger- eller stemningsord. Hold navn, samtaler, filnavn, opptak og brukerens instruksjoner utenfor søket. Bruk `related_to` med én returnert `track_id` i stedet for `query` for lignende musikk. Følg `next_offset` ved behov, også etter en tom filtrert side.
2. Sammenlign et lite utvalg på uttrykk, varighet og plass til tale. Hent utvalgte spor med `download_music(project, revision, track_id)`. Bruk UUID fra treffet. Oppdater revisjonen etter hvert kall. Ta vare på `media`, faktisk `duration_ms` og kreditering. `reused=true` betyr at importen finnes fra før. MP3-filene i mappen `Free To Use` ved prosjektet må følge med ved flytting.
3. Hør på plasseringen mot bildene når mulig. Med eksisterende video kan du prøve en låt i `audition` uten å redigere. Velg start og slutt etter frase, rom for en replikk og en naturlig avslutning. Et taggtreff alene sier lite om hvor godt dette fungerer.

## Plasser låtene og analyser tidslinjen

Skill mellom katalogens `track_id`, bibliotekets `media` og tidslinjens `sound_id`. Eksemplet under er ett element i `edit_timeline.edits`. Bytt ut ID-er, lengde og nivå etter behov.

```json
{"op":"music_sequence","media_ids":[12,13],"at_ms":0,"duration_ms":180000,"volume":0.25,"fade_ms":400}
```

- Bruk `music_sequence` for 1–64 låter i rekkefølge fra starten av hver kilde. Sett `duration_ms` på en tom tidslinje. Uten varighet fyller den resten av filmen. Siste låt kortes inn og overflødige ID-er utelates. Hvis musikken er for kort, velg mer musikk eller planlegg stillhet. Gjenta bare hvis ønsket. Ved overlapp med hørbar musikk, presise kildeutsnitt eller bytte av låt bruker du `soundtrack` med `song` etter å ha kontrollert eksisterende lyd.
- Finn opprettede lydklipp for endring nummer `i`, telt fra null. Bruk `groups[str(i)]` hvis feltet finnes, ellers `[created_ids_by_edit[i]]` for ett plassert spor. Kontroller `get_project(track="sounds")`, særlig etter flytting eller trimming.
- Kall `analyze_music` med prosjekt, nyeste revisjon og `sound_id` eller `sound_ids` i kronologisk rekkefølge uten overlapp. Mens status er `analyzing`, spør igjen med `analysis_id` og `wait_ms=20000`. Behold eventuell `share_id`. Les `highlights`, `events`, `beats_ms` og `cut_points_ms`. Hent flere sider med `offset=next_offset` per låt og `track_index` fra null for flere låter.
- Tidene for plasserte spor er absolutte på tidslinjen, også med trim. Hvis lydklippene overlapper, analyser ett `sound_id` av gangen eller analyser `media` fra kildepunkt null. Ved kildeanalyse bruker du bare slag innenfor hvert utsnitt og beregner `tidslinje_ms = at_ms + slag_i_kilden_ms - in_ms`. Energi er relativ per låt og måles før volum og toninger. Et foreslått dropp er et anslag. Lytt før du legger filmens vendepunkt der.
- Ved automatisk grovklipp bruker du `"rhythm":{"analysis_id":7}` med faktisk analyse-ID i `assemble_vlog`, uten `picks`, `bpm` eller `beat_offset_ms`. Hele analysen brukes. Bruk samme økt og revisjon. Etter en endring må du analysere på nytt før ny rytmestyrt plan. Ved manuell klipping kan du bruke tidskodene direkte. La noen bevegelser og setninger gå over slaget. Sjekk at bildeskiftet henger sammen også uten musikk.

## Klipp til det du hører

Et låtbytte og første tydelige slag i neste låt kan ligge på ulike tidspunkter. Hvis bildet skal skifte akkurat ved låtbyttet, bruk `sections` i `assemble_vlog` og la summen av kapittellengdene fram til skiftet treffe neste låts `at_ms`. Bruk `rhythm.analysis_id` for rytmen inne i kapitlene. Kontroller klippepunktet i utkastet. Faste kapittelgrenser telles ikke i `music.aligned_cuts`.

Finn noen få steder der musikk og bilde bør møtes. Prøv for eksempel å la en fot treffe bakken på slaget. Da kan selve klippet komme litt før. Sjekk både siste bevegelse i forrige bilde og første i det neste. Mindre justeringer i kildepunktet kan treffe bedre enn å flytte hele scenen. Kontroller at resten av tidslinjen fortsatt stemmer.

I en trailer kan en kort pause i musikken gjøre en reaksjon tydeligere. I en lang scene kan den samme pausen kjennes som et brudd. Prøv å tone ned musikken før talen, hold nivået gjennom små pust og vent med å løfte det til reaksjonen har landet. Lytt etter om romlyden plutselig forsvinner når du kutter.

## Lytt og lever

Legg gjerne lyd fra neste scene inn før bildet (J-klipp) eller la lyd henge igjen over neste bilde (L-klipp). Bruk `add_sound` med eget kildeutsnitt fra et opptak med lyd. Demp kameralyden på videoklippet der samme lyd ellers ville blitt spilt to ganger. Kontroller at ingen setninger starter eller slutter midt i et ord. Videoens inn- og uttoning påvirker også bildet.

Prøv `audition(from_ms=..., length_ms=5000, audio=true)` ved tale, låtbytte, høyeste energi og avslutning. Sammenlign samme intervall med og uten `song`. For å prøve uten dagens låt, bruk dens medie-ID i `media`, lydklippets ID i `replace_id` og `volume=0`. Juster nivå og toninger med `mix`, eller bruk samme `song` i `soundtrack` for et valgt bytte. Peak og RMS i dBFS forteller ikke om ordene er tydelige og er ikke en LUFS-måling. Si fra om du bare kunne lese nivåene.

Lytt på lavt avspillingsnivå. Hvis du mister ord, prøv lavere musikk før du løfter hele miksen. Sjekk summen av spor der lyder overlapper. Ved sammenligning av to mikser er det lettere å høre forskjellen ved omtrent lik opplevd lydstyrke.

Videoen bestemmer slutten. Kontroller siste frase og eventuelle klikk i ferdig eksport. Gi brukeren `music_credits` og `credit_reminder` fra fullført `export_status` i kopierbar form. Uten eksport bruker du prosjektets gjeldende `music_credits`. Et prosjekt uten bilde kan mangle dette feltet selv etter nedlasting. Ta da vare på opplysningene fra `download_music` og sjekk hvilke låter som faktisk høres etter klipping. Behold tittel, artist og kildelenke i publiseringsbeskrivelsen. Sjekk [Free To Use-vilkårene](https://freetouse.com/license) for aktuell bruk før publisering. Ikke lov at kommersiell bruk er dekket.
