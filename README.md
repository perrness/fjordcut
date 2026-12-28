# Fjordcut

Videoredigering på Mac med Apple Silicon. Klipp en reisevlogg selv, få hjelp fra en MCP-klient eller veksle mellom begge i samme prosjekt.

[Last ned for Apple Silicon](https://github.com/perrness/fjordcut/releases/tag/v0.1.0) · [Håndbok](docs/Manual-no.md) · [English](docs/English.md) · [Codex og Claude Code](docs/MCP.md) · [Bygg og tester](docs/Development.md)

![Fjordcut med et norsk testprosjekt, rutenett, forhåndsvisning, fargekontroller og fem typer spor](docs/editor.png)

*Visningen er fra appens lokale vindustest. Testen legger et gjengitt bilde fra prosjektet på samme sted som den separate videoflaten i macOS. Fjordmotivet og testopptakene er syntetiske.*

## Start

[Last ned Fjordcut 0.1.0 for Mac med Apple Silicon](https://github.com/perrness/fjordcut/releases/download/v0.1.0/Fjordcut-0.1.0-macOS-arm64.zip). Pakk ut ZIP-filen, flytt Fjordcut til Programmer og åpne appen. Første utgave er laget for macOS 13 eller nyere og testet på en M1 Pro med macOS 26.3. Ta sikkerhetskopi før du bruker den på viktige opptak.

Bygget har ingen Developer ID eller notarisering. macOS kan derfor stoppe appen ved første start. Kontroller kilden og SHA256SUMS.txt i utgivelsen. Se [Apples veiledning](https://support.apple.com/en-us/102445) hvis du stoler på nedlastingen. Fjordcut krever ingen konto eller abonnement. Redigering, lagring, analyse og eksport skjer lokalt. Eventuell bruk av din egen KI-klient følger vilkårene for den klienten.

Appen inneholder editoren, MCP-serveren og en separat FFmpeg. Når du har [bygd fra kildekode](docs/Development.md), kan du starte appen fra repoet.

~~~sh
open dist/Fjordcut.app
~~~

Trykk **Prøv eksempelet** på startsiden og velg en mappe. Fjordcut lager en egen, redigerbar kopi av **Vestlandet**. Dette er en 12 sekunders montasje av fem syntetiske stillbilder med animert GIF, tekst, instrumentalmusikk og fosselyd. Prøv å flytte klippepunktene eller bytte mellom prosjektmalene **Siste sollys** og **Morgendis**.

Velg **English** på startsiden eller **EN** øverst i editoren for engelsk. **Norsk** eller **NO** bytter tilbake. Språk, panelbredder og bibliotekvisning huskes på Macen.

## Første reisevlogg

1. Samle video, musikk, lyder, grafikk og eventuelle LUT-er i en mappe, for eksempel under Filmer. Velg **Nytt prosjekt** og lagre en fil som heter Reise.fjord i samme mappe. Undermapper fungerer også.
2. Slipp opptakene fra Finder i vinduet eller trykk **⌘I**. Når videosporet er tomt, legges de importerte videoene etter hverandre. Senere importer havner i biblioteket. Velg prosjektnavnet øverst for å justere bildeformat og bildefrekvens.
3. Før pekeren over et videokort for å se innholdet. Bruk **+** eller dobbeltklikk for å legge til video bakerst. Du kan også dra fra biblioteket til tidslinjen. Dra skillelinjen for å få flere kolonner, eller velg liste. Dobbeltklikk skillelinjen for å tilbakestille bredden.
4. Klikk på tidslinjen og trykk **B** for å dele en video. Dra i kantene for å trimme. Under kantklipping viser spilleren kildeopptaket med farger og utsnitt. Dra midten av klippet for å endre rekkefølgen. De andre videoklippene følger etter. Lyd, lag og merker beholder sine egne starttider.
5. Legg musikk og lyder ved spillehodet. Juster volum og inn- og uttoning i høyre panel. Høyreklikk på en video med lyd for å legge til bare lyden. Videosporet bestemmer filmens slutt, også når sangen er lengre.
6. Bruk **⌘T** for tekst. Dra en PNG eller GIF inn på tidslinjen. Velg et lag og dra i bildet for å flytte det. Høyre panel styrer størrelse, plassering, synlighet, varighet og lagrekkefølge. GIF-er går i sløyfe.
7. Dra en annen video til **Lag** for å legge et detaljbilde over hovedsporet. Du kan også holde ⌥ når du slipper, eller høyreklikke i biblioteket og velge **Legg til som videolag**. Velg **Fyll bildet** eller **Bilde i bilde**, og juster plassering og utsnitt i tid. Hvert videolag har egne farger. Lyden er dempet fra start og kan skrus opp under **Lyd**.
8. Velg **Eksporter** og bestem format, oppløsning og kvalitet. Gi filmen et ledig filnavn. Du kan fortsette å redigere mens appen eksporterer den versjonen du valgte.

### Finpuss klippene

- Hold ⌘ og klikk på de delene du vil redigere sammen. Bruk ⇧ for å velge en rekke. Du finner handlingene i **Rediger** og ved å høyreklikke på tidslinjen.
- Trykk **⌘C** eller **⌘X** og deretter **⌘V** ved spillehodet. Video settes inn i rekkefølge, med deling av klippet under spillehodet ved behov. Valgte lyder og lag beholder sin innbyrdes avstand. Andre lyder, lag og merker har faste tider. **⌘D** lager en kopi ved utvalget.
- Du kan kopiere klipp mellom prosjekter i samme appøkt. Selve klippene ligger i appen. Utklippstavlen på Macen får en kort etikett uten filstier. Vanlig kort tekst som limes inn på tidslinjen, blir en tittel.
- Kopier et ferdig gradert klipp, velg flere videoer og trykk **⌥⌘V**. Dette overfører alle fargeinnstillingene, inkludert kamera-LUT.
- Trykk **M** ved spillehodet for å skrive et notat. Klikk på et merke for å hoppe dit, dobbeltklikk for å redigere det. I samme vindu kan du flytte merker til spillehodet eller velge **Kopier tider og notater**. Notater etter filmens slutt blir liggende i listen.

### Hør musikken mot filmen

Importer lokal musikk og trykk **U**. Velg låt og juster startpunkt og volum. **A** spiller den nåværende miksen, **B** spiller forslaget mot samme del av filmen i opptil tolv sekunder. Kontroller om du legger til eller bytter ut en låt. **Enter** bruker forslaget og **Esc** avbryter. **⌘Z** angrer. Du kan avgrense et nytt musikkspor med **I** og **O**.

### Få en grovklipp fra en agent

Åpne **MCP** i prosjektet. Velg turmappen og kopier kommandoen for klienten din. Etter [tilkobling](docs/MCP.md) kan du velge varighet, klipperytme og fargestil i samme vindu. **Kopier klippeoppdrag** lager en tekst du kan endre før du sender den i Codex eller Claude Code.

> Klipp disse fire timene ned til 20 minutter for YouTube. Åpne med utsikten fra toppen, gå tilbake til reisen dit og la siste minutt være rolig. Bruk kjølige blågrønne skygger, varme høylys og naturlige hudtoner. La lyden av fjorden få god plass. Vis meg et utvalg ferdig graderte bilder før eksport.

Agenten kan skanne lokalt, søke etter motiver, se nummererte bildeark og lage en klippeplan med kapitler. Navngitte kapitler vises som merker, og et eksisterende notat på samme tidspunkt beholdes. Den kan bruke hele planen med én kort referanse. Klippene er redigerbare, og **⌘Z** kan angre hele grovklippen. Stikkprøver kan gå glipp av korte øyeblikk. Be agenten undersøke viktige partier tettere. Lytt selv etter ord og musikk som kuttes uheldig.

### Gi tilbakemelding på et bilde

Høyreklikk på en detalj i bildet. Skriv «la dette spille litt lenger» eller «litt mer farge her» og trykk **⌘Enter**. Kommentaren får filnavn, kildetid, klipp-ID og posisjonen du pekte på. **R** åpner også tilbakemelding. Marker et tidsrom med **I** og **O** før du trykker **R**.

![Et punkt i bildet og et ønske om å forlenge klippet](docs/feedback.png)

En aktiv agent kan vente på kommentarer med **get_feedback** og svare i samme operasjon som endringen. Appen viser når MCP lytter. Ventingen varer i opptil 45 sekunder per kall. Hvis agenten har avsluttet, blir forespørselen liggende i prosjektet til neste gang. Åpne samtalene med **⇧R**. **⇧⌘C** kopierer en klippreferanse hvis du foretrekker det.

Punktet markerer hva du mener. En vanlig fargejustering påvirker hele klippet. Hvis akkurat den delen du pekte på klippes vekk, beholdes kommentaren med status frakoblet.

### Bibliotek

Filtrer på video, lyd, musikk, tekst, grafikk eller LUT. Søk i navn og titler. Sorter etter når elementene ble lagt til, navn, varighet eller første bruk i filmen. Pilen snur rekkefølgen. Dette endrer aldri klippingen. Lydfiler på minst ett minutt merkes først som musikk. Høyreklikk for å endre kategori. Tekster i biblioteket kommer fra tidslinjen og kan kopieres til spillehodet.

### DJI og farger

Velg et klipp, åpne **Farge** og trykk **+** ved **Kamera-LUT**. Bruk en 3D .cube som passer både kameramodell og opptaksprofil. Sjekk for eksempel [DJIs LUT-bibliotek](https://www.dji.com/lut) eller [nedlastinger for Osmo Pocket 3](https://www.dji.com/osmo-pocket-3/downloads). Se etter riktig D-Log eller D-Log M til Rec.709. Kameraprofiler følger ikke med.

Kamera-LUT og LUT-styrke behandles før stilen. Start med **Nøytral**, **Reise**, **Solnedgang**, **Nordisk**, **Mono** eller **Klarhet**. Finjuster eksponering, kontrast, metning, varme, fargestikk, skygger, høylys og vignett. Dobbeltklikk en skyveknapp for å nullstille den. Den halvfylte sirkelen over bildet viser fargene uten korrigering. **Bruk farger på alle klipp** kopierer også kamera-LUT, så kontroller at opptakene passer sammen.

![Fjordcut med lysmåling, vektorskop og fire primærhjul](docs/grading.png)

**Hjul** lar deg balansere svartpunktet med Lift, mellomtonene med Gamma, høylysene med Gain og hele bildet med Offset. Dra i sirkelen for farge og under hjulet for nivå. **Kurver** viser en samlet RGB-kurve og separate røde, grønne og blå kanaler. Klikk for å legge til et punkt, dra for å flytte det og høyreklikk et indre punkt for å fjerne det.

**Maler** lagrer alle verdiene i prosjektet, også kamera-LUT. Velg en mal og tilpass den på hvert klipp. Å fjerne en mal endrer ingen klipp som allerede har fått fargene. Du kan skrive inn tre farger som #235E65 for skygger, mellomtoner og høylys. Paletten stiller inn hjulene med valgt styrke.

Trykk **G** for å vise bølgeform, RGB-parade eller histogram sammen med vektorskop, nivåer og fargeprøver. Målingene følger en nedskalert, ferdig sammensatt forhåndsvisning, inkludert eventuell tekst. De gir veiledende SDR-verdier. Trykk **G** igjen for biblioteket.

Prosjektet bruker Rec.709 SDR. 10-bits eksport bevarer flere nyanser innenfor dette fargerommet. Det finnes ingen egen HDR-mastering eller automatisk gjenkjenning av loggprofil. 3D-tabeller kan ha 2–65 punkter per akse med normalisert domene 0–1. Eksponering er en forenklet justering i kodet RGB.

### Formater

Appen prøver først macOS sin mediemotor. Vanlige MOV- og MP4-filer med H.264, HEVC og ProRes kan redigeres direkte på kompatible maskiner. Ved behov lager FFmpeg en lokal MOV-kopi. Appen forsøker å beholde videostrømmen, og koder ellers om i full bildestørrelse. Første åpning av slike filer kan ta tid og kreve ekstra diskplass. Originalene beholdes.

- Flere videoformater omfatter blant annet MKV, AVI, WebM, MXF, MPEG-TS, MTS, M2TS, MPEG, OGV, FLV, WMV og 3GP.
- Lyd omfatter blant annet WAV, AIFF, M4A, AAC, MP3, FLAC, Ogg og Opus. Bilder omfatter PNG, JPEG, HEIC, TIFF, WebP og GIF.
- [Filtypene som importvinduet kjenner](src/media.rs) sier hvilke filer du kan velge. Innholdet må også kunne dekodes. Låste filer, enkelte proprietære kameraformater, skadde filer og noen kombinasjoner av beholder og kodek kan falle utenfor. Fjordcut bruker én videostrøm og første lydspor fra hver fil. Bilder og GIF-er brukes som lag over video.

| Eksport | Koding |
| --- | --- |
| MP4 | H.264 med AAC, HEVC Main 10 med AAC eller AV1 10-bit med AAC |
| MOV | H.264 eller HEVC Main 10 med AAC, ProRes 422 eller 422 HQ med PCM |
| MKV | H.264 eller HEVC Main 10 med AAC, VP9 eller AV1 med Opus |
| WebM | VP9 eller AV1 med Opus |
| AVI | MPEG-4 Part 2 med MP3 |
| GIF | Animert sløyfe uten lyd |
| Lydmiks | WAV, FLAC, MP3 eller M4A med AAC |

Videovalgene er SD (854 × 480), HD (1280 × 720), Full HD (1920 × 1080), QHD (2560 × 1440) og 4K UHD (3840 × 2160). Velg 16:9, 9:16 eller 1:1. Ved stående bilde byttes bredde og høyde. Kvadrat bruker den korte siden. Bildefrekvensene er 23,976, 24, 25, 29,97, 30, 50, 59,94 og 60. AV1 og VP9 kan ta vesentlig lenger tid å eksportere. En animert GIF i høy oppløsning kan bli svært stor.

Ved H.264 i MP4 kan du velge **YouTube**. Da bruker Fjordcut Rec.709, AAC-stereo hvis prosjektet har lyd, og en videobitrate tilpasset oppløsningen og bildefrekvensen. Velg helst samme bildefrekvens som opptaket. Fjordcut lager en lokal fil. Du styrer selv eventuell publisering. En aktiv videoeksport ber macOS utsette automatisk dvale. La lokket stå åpent under en lang eksport. Se [YouTubes anbefalinger for opplasting](https://support.google.com/youtube/answer/1722171?hl=no).

Skjermknappen over bildet veksler mellom lett (360p), normal (540p) og skarp (720p) forhåndsvisning når det er plass. Dette påvirker ikke eksporten.

### Prosjektfiler og personvern

**Lagre underveis.** Fjordcut lagrer arbeidet automatisk i en .fjord-fil. Du kan også trykke **⌘S**. Filen inneholder redigeringene, absolutte stier til originalene og inntil 40 trinn du kan angre eller gjøre om etter at prosjektet er åpnet på nytt. Historikken forkortes ved behov for å holde prosjektfilen under 32 MiB. En kildevideo eller tidslinje kan være opptil 24 timer. Hovedsporet er sammenhengende og bestemmer varigheten. Tidspunktene lagres i millisekunder.

**Fortsett der du slapp.** Spillehode, markert element, tidslinjezoom og rulleposisjon huskes lokalt for de åtte siste prosjektene. Fjordcut bruker disse når du åpner samme revisjon igjen. Å flytte spillehodet endrer ikke prosjektet som agenten leser.

**Ta vare på en utgave.** Åpne klokkeikonet eller bruk **⌥⌘S** og gi versjonen et navn, for eksempel «Før agentklipp». Versjonene er egne prosjektfiler ved siden av prosjektet i en mappe som Reise.fjord.history. Når du henter tilbake en versjon, blir det ett steg du kan angre. Bruk **⇧⌘S** hvis du vil arbeide videre i en ny fil. Alle disse filene bruker de samme originalene. Ta sikkerhetskopi av både originaler, prosjektfil og versjonsmappe.

**Når filer er flyttet.** Klikk på prosjektnavnet og velg **Finn manglende filer i en mappe**. Se gjennom treffene før du bruker dem. For én fil med nytt navn kan du høyreklikke i biblioteket. Fjordcut sjekker medieegenskaper og for nye importer også størrelse og stikkprøver fra filen. Det er ingen full sammenligning av hele innholdet.

macOS kan be om tilgang til originaler i beskyttede mapper når du åpner et prosjekt som er opprettet av en annen prosess. Se [Apples forklaring på mappetilgang](https://support.apple.com/guide/mac-help/control-access-to-files-and-folders-on-mac-mchld5a35146/mac). En praktisk plassering for video og prosjekter er en egen turmappe under Filmer.

Innstillinger og listen over sist åpne prosjekter ligger i ~/Library/Application Support/Fjordcut. Konverterte arbeidskopier ligger i ~/Library/Caches/Fjordcut. Du kan fjerne en arbeidskopi når prosjektet er lukket. Den gjenskapes ved behov fra originalen.

### Hurtigtaster

**F1** åpner den søkbare håndboken. Trykk **⌘/** eller bruk tastaturikonet for [hele listen over hurtigtaster](docs/Manual-no.md#hurtigtaster).

| Tast | Handling |
| --- | --- |
| J, K, L | Spol bakover, stopp eller spill fremover. Gjenta J eller L for 2× og 4×. |
| ←, →, ↑, ↓ | Ett bilde til siden eller forrige og neste klippepunkt. |
| I, O, ⌥X | Marker start, slutt eller fjern tidsrom. |
| P, ⇧P | Spill eller gjenta markert område eller klippet ved spillehodet. |
| B, Q, W | Del, trim starten eller trim slutten. |
| S, F, V, G | Fest til kanter, stor visning, sammenlign farger, fargemåling. |
| R, ⇧R | Kommenter eller åpne samtalene med agenten. |
| ⌘S, ⌥⌘S, ⌘E | Lagre, åpne arbeidsversjoner, eksporter. |

[Bruk Codex eller Claude Code til å klippe](docs/MCP.md) · [Slik fungerer den lokale byggingen](docs/Development.md) · [Om fjordbildet](assets/README.md)

## Lisens

Fjordcut er tilgjengelig under [MIT-lisensen](LICENSE). Behold opphavsrettsmerknaden og lisensteksten ved videre bruk. Den [separate FFmpeg-utgaven](THIRD_PARTY.md) med x264 og x265 distribueres under GPLv2. Du finner [tilhørende kildekode, byggeskript og lisensfiler](https://github.com/perrness/fjordcut/releases/download/v0.1.0/Fjordcut-0.1.0-codec-sources.tar) ved siden av appen i utgivelsen. Tredjepartskomponentene har egne vilkår. Se [FFmpegs oversikt](https://www.ffmpeg.org/legal.html) om lisensene og mulige patentbegrensninger.
