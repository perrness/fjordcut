# Håndbok for Fjordcut

## Kom i gang

Lag en kort film før du går løs på en lang reise. Velg Prøv eksempelet på startsiden og en mappe der du kan lagre. Vestlandet er en redigerbar film med fem bilder, tekst, musikk, en GIF og lyd fra en foss.

### Lag ditt eget prosjekt

Legg opptak, musikk og grafikk for én tur i en egen mappe. Lag et nytt prosjekt med ⌘N og lagre .fjord-filen i samme mappe. Dette gjør det enkelt å gi en agent tilgang til akkurat denne turen.

Dra to videoer inn fra Finder. Første import fyller det tomme videosporet. Klikk på prosjektnavnet øverst og velg bildeformat og bildefrekvens. Bruk gjerne samme bildefrekvens som kameraet.

### Lag det første kuttet

Start med mellomrom. Stopp rett før noe interessant skjer og trykk Q for å fjerne den første delen av klippet. Trykk P for å se klippet. Bruk ⌘Z hvis starten ble for brå.

Trykk ⌘E for å lage en film. En MP4-fil med H.264 i 1080p er et praktisk førstevalg. F1 åpner denne håndboken. Tastatursymbolet øverst går rett til hurtigtastene.

### Oppdater Fjordcut

Klikk på Oppdatering tilgjengelig øverst til høyre. Fjordcut laster ned oppdateringen og kontrollerer signaturen. Du kan avbryte nedlastingen eller lukke vinduet og redigere videre. Klikk på fremdriften øverst for å åpne vinduet igjen.

Når det står Klar til omstart, velger du Installer og start på nytt. Fjordcut lagrer prosjektet og åpner det igjen etter omstart. Vent til eventuell import eller eksport er ferdig. Du kan også fortsette å jobbe og la oppdateringen installeres når du avslutter. macOS kan be om tillatelse til å erstatte appen.

Fra versjon 0.1.4 eller eldre må du installere den nye appen manuelt én gang. Avslutt Fjordcut, pakk ut ZIP-filen fra GitHub og erstatt appen i Programmer. Prosjektene dine ligger separat.

Fjordcut ser etter oppdateringer på GitHub ved oppstart og hver tolvte time mens appen er åpen. Hvis sjekken mislykkes, prøver appen igjen etter én time. Ingen prosjektdata sendes.

Velg Fjordcut → Se etter oppdateringer… for å sjekke selv, lese om endringene eller slå av automatisk sjekk.

## Bibliotek

Trykk ⌘I for å importere flere filer. Velg type under søkefeltet. Søk med ⌘F etter et filnavn eller innholdet i en tittel. Sorter etter navn, varighet, når du importerte eller hvor i filmen et element først er brukt. Pilen snur rekkefølgen. Klippene i filmen blir stående.

### Finn et klipp

Dra i skillelinjen for å gi miniatyrene mer plass. Rutenettet endrer antall kolonner. Dobbeltklikk på skillelinjen for å få tilbake standardbredden. Du kan også velge liste.

Før pekeren over et videokort for å se flere bilder fra opptaket. Klikk på et element som allerede er brukt for å gå til første forekomst. Dobbeltklikk eller bruk pluss for å legge til en kopi på tidslinjen.

### Filer som krever konvertering

Fjordcut prøver først å åpne filen direkte. Ved behov kan FFmpeg lage en lokal arbeidskopi. Det kan kreve både tid og diskplass. Originalen beholdes. Enkelte kodeker, låste filer og spesielle kameraformater må du konvertere på forhånd.

## Klipping

Hovedsporet er sammenhengende og bestemmer filmens lengde. Dra midt på et klipp for å endre rekkefølgen. Dra i kanten for å endre start eller slutt. Andre hovedklipp følger etter. Lyd, lag og merker blir på sine egne tider.

### Finn riktig bilde

Bruk J eller L for å se bakover eller fremover. Flere trykk gir 2× og 4×. Bakovervisningen er lydløs og hopper mellom bilder. K stopper. Bruk piltastene til å gå ett bilde om gangen. ⇧ og en pil flytter ti bilder til siden.

Bruk I og O for å markere starten og slutten på et tidsrom. Trykk P for å spille utvalget eller ⇧P for å gjenta det. Uten markert tidsrom spiller P videoklippet ved spillehodet. Fjern markeringen med ⌥X.

### Velg format og flytt utsnittet

Klikk på formatet over spilleren. Velg 16:9, 9:16 eller 1:1 for hele prosjektet. Hvert klipp beholder innstillingene sine. Vil du beholde den brede filmen og jobbe videre i 9:16, velger du Lag mobilkopi. Lagre kopien i samme mappe. Den åpnes med klipp som fyller mobilskjermen. Video på låste lag beholder bredden i prosent av bildet.

Sett spillehodet på klippet du vil endre. Velg Fyll og dra bildet i spilleren. Hvis personen står til venstre i opptaket, drar du bildet mot høyre. Bruk Zoom under Klipp for å komme nærmere. Knappen med siktekorset sentrerer bildet. Tilpass viser hele opptaket ved 1× zoom og kan gi svarte felt. Har du valgt et element på et synlig, ulåst lag, flytter du elementet når du drar. Velg hovedklippet for å flytte videoen igjen.

Et vanlig utsnitt gjelder hele klippet. Angre et drag med ⌘Z.

### Følg en person i bevegelse

Velg et klipp på hovedsporet og åpne Klipp → Følg motiv. Dra i tidslinjen til du ser personen tydelig. Vinduet viser hele originalbildet, så du kan også velge noen som står utenfor mobilutsnittet. Klikk på en tydelig detalj som følger personen, for eksempel en jakkelomme. Rammen viser hvor mye av bildet som blir med.

Velg Start sporing. Fjordcut følger farger og detaljer framover og bakover fra bildet du valgte. Analysen skjer lokalt. Dra i tidslinjen for å sjekke resultatet, særlig der noen krysser bildet eller motivet forsvinner. Ved usikre treff åpnes forhåndsvisningen ved første usikre bilde. Utsnittet flyttes jevnt over korte opphold mellom treff og blir stående ved lengre opphold. Sporingen kjenner ikke igjen personer og kan følge feil motiv. Bruk Velg på nytt for å prøve et annet punkt eller Avbryt for å beholde klippet slik det var. Hvis noen endrer prosjektet eller bytter ut opptaket, lukkes utkastet. Velg motivet på nytt i det oppdaterte klippet.

Velg Bruk sporing for å lagre bevegelsen i prosjektet. Klippet forblir helt, med samme lyd, hastighet og lengde. Sporing bruker Fyll, beholder zoom og nullstiller manuell forskyvning. Utsnittet kan bare flyttes der bildet er større enn rammen. Øk zoom eller bytt til 9:16 ved behov. Dra i spilleren for å forskyve hele bevegelsen. Stopp eller Tilpass gir fast utsnitt igjen. Angre en endring med ⌘Z. Hvis utsnittet og sporingen er uendret, får du ikke et ekstra angresteg.

### Del og sett sammen

Trykk B for å dele valgt lyd eller lagelement ved spillehodet. Når du velger et helt lag, kan du dele det ene elementet som ligger under spillehodet. Velg ett element hvis flere overlapper. Velg hovedsporet for å dele hovedvideoen. Q beholder delen av hovedklippet etter spillehodet. W beholder delen før. Når du flytter lyd eller lag, kan S hjelpe deg å treffe en klippekant.

Velg flere elementer med ⌘-klikk eller en serie med ⇧-klikk. Bruk ⌘C eller ⌘X og deretter ⌘V. Video settes inn ved spillehodet. Valgte lyder og lag beholder avstanden seg imellom. Du kan kopiere mellom prosjekter i samme appøkt.

### Endre hastigheten

Velg et videoklipp og åpne Klipp. Dra Hastighet fra 0,25× til 4×. Kameralyden følger klippet, mens musikk og lydeffekter blir stående på tidslinjen. Dobbeltklikk på skyveknappen for å gå tilbake til 1×.

Ved eksport behandles kameralyden med endret tempo i en midlertidig, ukomprimert fil. Beregn rundt 12 MB per minutt for den delen av filmen. Avspillingen og eksporten bruker ulike metoder for å bevare tonehøyden. Lytt gjennom resultatet ved store endringer.

### Merker

M åpner merker og notater. Skriv inn et kort kapittelnavn og trykk Enter. Klikk et merke for å gå dit og dobbeltklikk for å redigere det. Kopier tider og notater gir en kapittelliste.

## Lag og tekst

Trykk på + Lag ved siden av Tidslinje for å legge et tomt lag øverst. Dra video, bilder eller GIF-er fra biblioteket til laget. Du kan også dra et element på tidslinjen opp eller ned til et annet lag.

Klikk på et ledig sted i et synlig, ulåst lag for å plassere spillehodet. Trykk på Tekst, lim inn et kopiert element med ⌘V eller dobbeltklikk på en synlig tittel i biblioteket. Det nye elementet havner der du klikket. Trykk ⇧⌘A for å fjerne markeringen, også når laget er tomt.

Dra i prikkene eller navnet til venstre for å flytte hele laget. Det øverste laget vises foran de andre. Hold et lag eller klipp ved øvre eller nedre kant av sporene for å rulle mens du drar. Klikk på navnet for å velge innholdet, eller dobbeltklikk for å gi laget et navn. Elementer som overlapper på samme lag vises på egne linjer.

Bruk øyet for å skjule både bilde og lyd i forhåndsvisningen og den eksporterte filmen. Når du kopierer eller dupliserer skjulte elementer på tidslinjen, får kopiene et eget skjult lag. Lås laget med hengelåsen for å beskytte det mot endringer. Du kan fortsatt markere og kopiere elementer fra låste lag, også sammen med elementer fra andre lag. Trykk på hengelåsen igjen for å låse opp.

Klikk på lagnavnet og trykk Slett for å tømme et ulåst lag. Den tomme raden forblir valgt, så du kan legge inn nytt innhold der.

For å fjerne hele laget, åpne menyen med de tre prikkene eller høyreklikk på navnet og velg Slett lag… Har laget innhold, må du bekrefte slettingen. Importerte medier blir i biblioteket. Titler på laget forsvinner fra tekstlisten. ⌘Z henter tilbake laget med alt innhold.

### Titler

Trykk ⌘T for å lage en tittel eller lim inn kort tekst fra Macen på tidslinjen. Endre tekst, stil og varighet i høyre panel. Dra i forhåndsvisningen for å plassere et element. Når du har valgt hele laget, følger panelet elementet du nettopp flyttet. Velg ett element først hvis flere overlapper.

Kopieringsknappen i biblioteket beholder en skjult tittel skjult. Drar du tittelen til et bestemt lag, følger kopien synligheten til det laget.

### Lag undertekster fra tale

Velg Tidslinje → Lag undertekster… når du har klippet ferdig. For én samtale kan du først merke starten med I og slutten med O. Velg talespråk og trykk Transkriber. Whisper Turbo følger med appen og gjenkjenner tale på Macen uten nett eller konto.

Fjordcut bruker lyden du hører fra video, videolag og lydspor. Spor merket som musikk utelates som standard. Har du et langt intervju i en egen lydfil, kan du ta med musikkspor eller endre kategorien til Lyd i biblioteket.

Se gjennom forslaget og legg til tekstene. Klikk på et tekstlag for å rette navn og dialektord. Dra i kantene for å justere tiden. Tekstene følger tidslinjen og blir en del av bildet ved eksport. Etter nye klipp bør du sjekke tidene igjen. ⌘Z angrer hele innsettingen.

Du kan også be en tilkoblet agent om å «legge inn undertekster på de norske samtalene». Agenten kan bruke resultatet uten å hente selve teksten. Ber du agenten lese teksten, kan klienten sende den til sin leverandør.

### Bilder og animasjoner

Dra en PNG eller en GIF fra biblioteket til tidslinjen. Velg laget og juster størrelse, gjennomsiktighet og inn- eller uttoning. GIF-en går i sløyfe så lenge laget er synlig. Legg inn video først for å gi filmen varighet.

### Bilde i bilde

Slipp en video på et lag eller hold ⌥ når du slipper. Velg om videoen skal dekke hele bildet eller ligge som et mindre bilde over hovedklippet. Gi den egne farger. Du kan skru opp lyden under Lyd. Nye videolag starter uten lyd.

For å la intervjulyden fortsette over et detaljbilde, legg detaljbildet på et lag og behold intervjuet på hovedsporet.

## Lyd og musikk

Importer egen musikk eller lyd du har rett til å bruke. Lydfiler på minst ett minutt havner først under Musikk. Høyreklikk på et kort for å bytte kategori. Kategoriene følger filen overalt i prosjektet.

### Finn gratis musikk

Velg Finn musikk nederst i biblioteket eller Tidslinje → Finn musikk. Bla i gratislåtene fra Free To Use, velg en stemning eller søk på engelsk etter for eksempel «ambient». Rull ned for å hente flere treff. Trykk på en låt for å lytte eller sette på pause. Klikk i lydbølgen for å hoppe i låten. Lignende finner flere låter i samme stil.

Prøvelytting endrer ingenting i prosjektet. Velg Last ned for å lagre en MP3 i mappen Free To Use ved siden av .fjord-filen. Låten vises under Musikk. Har du bilder på tidslinjen, kan du velge Prøv i film og deretter Enter for å beholde valget. Du kan angre importen. Filen blir liggende slik at du kan gjøre om.

Søk og låt-ID sendes til Free To Use. Opptak sendes ikke til musikktjenesten. Du trenger nett for å finne og hente låter. Når de er lagret, kan du redigere og eksportere uten nett. Ta med musikkmappen når du flytter prosjektet.

Hvis Fjordcut melder at en låt er endret, velg Finn originaler og pek på mappen med den opprinnelige MP3-filen. Har du gitt filen nytt navn, høyreklikker du på låten i biblioteket og velger Koble til original.

Gratislisensen gjelder egne, ikke-kommersielle innlegg i sosiale medier med kreditering i beskrivelsen. Se Vilkår i musikkvinduet. Høyreklikk på en nedlastet låt i biblioteket for å kopiere krediteringen.

### Sammenlign to mikser

Sett spillehodet der musikken skal begynne. Du kan også avgrense en ny låt med I og O. Trykk U og velg en lydfil. Låtstart bestemmer hvor i selve låten avspillingen begynner. Juster volumet i samme panel.

A spiller dagens miks. B spiller forslaget, opptil tolv sekunder. Velg om du skal erstatte et musikkspor ved spillehodet eller legge til en ny låt. Ved bytte beholdes starttid og inn- og uttoning så langt låten rekker.

Enter bruker valget og plasserer musikken. Esc avbryter. Du kan angre en endring med ⌘Z. Lengden på videosporet bestemmer hvor mye lyd som kommer med i eksporten.

### Behold stemmer og miljølyd

Høyreklikk på en video i biblioteket for å legge til bare lyden. Velg en lyd på tidslinjen, juster volumet og gi den korte toninger. Lytt til overgangen med ⇧P. En egen lyd på tidslinjen kan deles med B og mikses i flere deler.

## Farger

Velg videoen eller videolaget og trykk 1. Når du har valgt et helt lag med flere elementer, viser panelet elementet ved spillehodet. Klikk på videoen du vil justere hvis flere elementer overlapper. Trykk V for å veksle mellom originalfargene og den redigerte versjonen. Dette endrer bare forhåndsvisningen.

### DJI D-Log og D-Log M

Velg pluss ved Kamera-LUT og hent en 3D .cube som stemmer med akkurat kameraet og opptaksprofilen. Sjekk om opptaket er D-Log eller D-Log M. Start med teknisk konvertering til Rec.709. Bruk ingen slik LUT på klipp som allerede har riktig fargerom.

Hvis du fjerner videoen mens en LUT importeres, finner du fortsatt LUT-en i biblioteket. Velg et videoklipp, høyreklikk på LUT-en og velg Bruk på valgt videoklipp.

### Balanser bildet

Start nøytralt. Bruk G for å følge bølgeform, RGB-parade og vektorskop mens du justerer eksponering, varme og fargestikk. Målingene er fra et nedskalert, sammensatt SDR-bilde og kan inkludere tekst og lag.

Under Hjul justerer Lift de mørke områdene, Gamma mellomtonene, Gain høylysene og Offset hele bildet. Dra i et hjul for farge og under det for nivå. Under Kurver kan du legge til punkter, dra dem og høyreklikke på et indre punkt for å fjerne det.

### Lag en stil

Bruk en mal eller en palett som utgangspunkt. Skygger i blågrønt og varmere høylys kan binde sammen reisebilder tatt i skiftende vær. Finjuster hvert klipp. Dobbeltklikk på en skyveknapp for å nullstille den.

Lagre verdiene som en mal i prosjektet. ⌘C og ⌥⌘V kopierer også kamera-LUT. Kontroller profilene når du bruker samme mal på flere kameraer. Prosjektet er Rec.709 SDR, også ved 10-bits eksport.

## KI-assistent og svar

Trykk KI-assistent. For Claude Desktop må mediene ligge i samme mappe som den åpne .fjord-filen eller i undermapper. Klienten kan dele tekst, filnavn, bilder og lydutdrag med KI-tjenesten.

### Claude Desktop

Trykk Installer og godkjenn Fjordcut i Claude Desktop. Hvis du ikke får opp installasjonen, følg veiledningen i panelet eller velg Vis hjelp. Åpne Innstillinger → Skrivebordsapp → Utvidelser i Claude. Velg Vis Fjordcut.mcpb i Fjordcut og dra filen til Utvidelser i Claude.

På Windows kan du åpne Claude fra Start-menyen. Du trenger ikke finne Claude.exe. Hvis du heller vil bruke filvelgeren, velg Kopier filsti i Fjordcut. Under Utvidelser i Claude velger du Avanserte innstillinger → Installer utvidelse. Lim inn stien i Filnavn og godkjenn.

Installert betyr at Fjordcut har funnet utvidelsen hos Claude. Trykk Administrer og velg Konfigurer ved Fjordcut i Claude. Under Lokale MCP-servere ser du om tjenesten kjører.

Etter at du har flyttet Fjordcut eller fått en ny versjon av utvidelsen, kan det stå Oppdater utvidelsen. Velg i så fall den lenken og godkjenn i Claude. Hvis det står Installert uten en oppdateringslenke og Fjordcut mangler i listen i Claude, velg Administrer → Lag ny installasjonsfil i Fjordcut.

Velg Del film i Fjordcut. Lukk panelet og spør Claude «Kan du lage en grovklipp på 45 sekunder av filmen jeg deler fra Fjordcut?» Utvidelsen kan lese og redigere den delte filmen med mediene i biblioteket. Import og eksport gjør du i Fjordcut. Velg Stopp deling når du er ferdig. Delingen stopper også når du lukker eller bytter film. Hvis en annen app erstatter eller overskriver filmfilen, må du åpne og dele den på nytt.

Vil du at Claude skal finne og laste ned musikk, huk av for Tillat musikksøk og nedlasting fra Free To Use før du velger Del film. Valget gjelder bare denne delingen. Stopp deling avbryter også pågående musikksøk og nedlastinger fra Claude.

### ChatGPT

Velg Vis oppsett og trykk Koble til ved Codex. Velg Codex i ChatGPT-appen og åpne samme prosjektmappe i en ny lokal økt. Godkjenn Fjordcut og lim inn instruksen fra filmen. Bruk bare en mappe du stoler på. Codex får tilgang til hele mappen.

### Codex og Claude Code

Trykk MCP-innstillinger og velg en egen mappe for prosjektet og mediene. Trykk Koble til ved Codex eller Claude Code. Åpne samme mappe i en ny lokal økt. Godkjenn mappen og Fjordcut når klienten spør.

Klar betyr at oppsettet er lagret i mappen. Aktiv økt betyr at klienten har startet serveren. Koble fra fjerner oppsettet for nye økter. Lukk aktive økter i klienten. Innstillingsfilene inneholder lokale filstier. Sjekk dem før du deler mappen.

Bruk en klient du stoler på. Den kan sende tekst, filnavn, bilder og lydutdrag til modelltilbyderen. Vilkårene og bruksgrensene for kontoen din gjelder.

### Fjordcut skill

Fjordcut skill er en valgfri veiledning for historiefortelling, klipp, farger, musikk og lydmiks. Trykk Mer info i KI-assistent for å se hvordan du bruker den.

Åpne en film eller velg en prosjektmappe. Huk av for Codex eller Claude Code ved Fjordcut skill. Sjekk hele stien og trykk Installer ved ønsket klient. Codex får filene i .agents/skills/fjordcut og Claude Code i .claude/skills/fjordcut under prosjektmappen. Du kan kopiere stien og velge Vis i mappe etter installasjonen. Fjordcut overskriver ikke egne endringer.

Koble til under MCP-innstillinger for å gi agenten tilgang til filmen. Åpne samme mappe i en ny lokal økt og skriv $fjordcut i Codex eller /fjordcut i Claude Code etterfulgt av oppdraget ditt. Koble fra lar veiledningen ligge i mappen.

### Bestill en grovklipp

Velg varighet, rytme og farger og kopier klippeoppdraget til klienten. Beskriv turen, hvilke scener som må være med, og hvilken stemning du vil ha. Be om en arbeidsversjon før større endringer og et bildeark før eksport.

Velg 9:16 · Reels, Shorts, TikTok for en kort mobilfilm. Prøv «Lag en Reel på 30 sekunder. Start med hoppet, hold skiløperen i bildet og vis meg utsnittene før eksport.» Agenten kan velge klipp, følge et motiv i bevegelse og kontrollere den stående filmen. Be den for eksempel følge skiløperen i rød jakke gjennom hele klippet og sjekke både starten, midten og slutten. Med Claude Desktop kan du lage en mobilkopi i spilleren og dele den før du starter.

Har du ikke valgt musikk, kan du be agenten finne den i klippeoppdraget. Prøv «Finn stemningsfull musikk som passer fjellturen. La det være rolig i starten, bruk flere låter ved behov og klipp til takten. Demp musikken under tale.» Agenten kan se på utvalgte bilder, søke etter passende låter, hente dem til prosjektet og legge dem etter hverandre.

Har du allerede valgt musikk, legg låtene på tidslinjen og merk dem som Musikk før du kopierer oppdraget. Agenten kan følge takten i den delen du har valgt av hver låt. Overlapper låtene, si hvilken som skal styre rytmen.

Agenten kan undersøke lokale stikkprøver, velge kapitler og bygge en redigerbar film. Stikkprøver kan overse et kort øyeblikk eller et viktig ord. Sjekk historien, stemmene og rytmen selv.

### Pek rett i bildet

Høyreklikk der du mener og skriv «la dette spille litt lenger». Bruk R for et bilde eller et helt klipp. Marker med I og O før R for å kommentere et tidsrom. ⌘Enter lagrer meldingen i prosjektet. Klikk på lagnavnet før du peker for å feste kommentaren til elementet ved spillehodet. Hvis flere elementer overlapper på laget, velger du først det du vil kommentere.

### La agenten lytte mens du ser filmen

Når du har koblet til, trykk på Kopier lytteprompt i MCP-innstillingene eller under ⇧R. Lim den inn én gang i Claude Code eller Codex i samme prosjektmappe. Prompten ber agenten behandle både åpne og nye ønsker. Agenten lytter etter skriftlige kommentarer. Fjordcut bruker ikke mikrofonen til dette.

MCP lytter eller Deler og lytter betyr at agenten venter på en kommentar til denne filmen. Høyreklikk i bildet, skriv «litt mer farge her» og trykk ⌘Enter. Se videre. Trykk ⇧R for å lese svaret eller følge opp med «litt mindre» i samme samtale.

Indikatoren kan forsvinne mens agenten jobber eller venter på godkjenning. Sjekk klienten hvis den ikke kommer tilbake. Kommentarene er lagret selv om økten stopper. Stopp oppdraget i klienten før du behandler en samlet runde. Økten fortsetter hvis du bare lukker panelet i Fjordcut.

### Behandle kommentarene samlet

Lagre kommentarer mens du ser filmen. Snakkeboblen teller åpne samtaler. Trykk ⇧R, velg Codex eller Claude Code og trykk Behandle kommentarer. Tallet på knappen viser hvor mange åpne samtaler som blir med. Fjordcut starter den lokale klienten du er logget inn i. Du trenger ingen lytteøkt eller egen server.

Klienten får tekst, tider og innstillinger for det du har markert. Du kan legge ved et bildeark med små stillbilder og markeringene dine for denne runden. Knappen kan justere lengde, farger, utsnitt, lydnivå, toninger, titler og overlegg. En nål peker på motivet. Fargen endres for hele klipp. I et markert område kan du be om «litt mer farge» for å øke metningen fra hvert klipps eget nivå, eller «sett metningen til 1,2» for en felles verdi. Bruk den tilkoblede MCP-klienten for større oppgaver.

For å dempe musikk under en video, marker musikksporet før du kommenterer. Ved et klippepunkt i samme opptak må det være plass til å forlenge bildet uten å vise samme sekvens to ganger. Lyd og lag kan bare forlenges så langt hovedsporet rekker.

Vent med å redigere til runden er ferdig. Svar og endringer lagres samlet. Velg Angre runden eller trykk ⌘Z i samtalelisten. Gjør om med ⇧⌘Z. Hvis du avbryter, klienten feiler eller prosjektet endres, lagres ingen delvise resultater. Når du åpner en besvart samtale igjen, ser du det gamle svaret. Skriv en ny melding for å ta den med i neste runde.

Hvis to kommentarer ber om samme justering, endres hvert klipp bare én gang. Foreslår klienten ulike verdier for samme innstilling på ett klipp, kan du samle ønskene i én samtale, merke den andre som ferdig og prøve igjen.

Et punkt følger samme kildebilde når klippet flyttes. Hvis bildet er klippet bort, blir samtalen merket som frakoblet. ⇧⌘C kopierer en referanse med tid og filnavn hvis du vil sende den manuelt.

Hvis en annen redaktør deler, fjerner eller erstatter et element på et lag mens du skriver, beholder Fjordcut utkastet. Du kan fortsatt svare i en eksisterende samtale selv om laget er slettet. Hvis selve samtalen er borte eller en ny kommentar har mistet bildet sitt, velger du ønsket klipp på tidslinjen og trykker R for å fortsette. Du kan også velge Forkast utkast.

## Prosjektfiler

Du kan åpne eldre .fjord-filer med angrehistorikken i behold. Etter første lagring krever prosjektet en versjon av Fjordcut som støtter de nye lagene. Ta en kopi før du redigerer hvis du fortsatt trenger en eldre versjon.

Fjordcut lagrer endringer automatisk. Trykk ⌘S for å lagre med en gang. Prosjektet husker inntil 40 trinn med angre og gjør om. Eldre trinn fjernes når filen nærmer seg grensen på 32 MiB. En kilde eller tidslinje kan være inntil 24 timer.

### Før du prøver en ny versjon

Trykk ⌥⌘S og gi versjonen et navn. Når du gjenoppretter en versjon, kan du angre med ⌘Z. Bruk ⇧⌘S for å lage et annet prosjekt du vil fortsette med ved siden av det første.

### Ta sikkerhetskopi

.fjord-filen inneholder redigeringer og filstier. Kopier også originalene, LUT-ene og mappen med endelsen .fjord.history. Åpner du samme prosjekt på nytt på denne Macen, kan du fortsette fra det siste spillehodet.

Hvis filer er flyttet, trykk på prosjektnavnet og velg å finne manglende filer. Sjekk treffene før du godtar. En enkelt fil kan kobles til igjen fra bibliotekets høyreklikkmeny.

## Eksport

Trykk ⌘E. Sjekk format, størrelse og bildefrekvens. Velg et ledig filnavn med riktig endelse. Eksporten bruker en kopi av prosjektet slik det var da du startet. Du kan fortsette å klippe mens den arbeider.

Har du brukt låter fra Free To Use, velg Kopier kreditering i eksportvinduet. Lim inn teksten med titler, artister og lenke i beskrivelsen når du deler filmen på YouTube, Instagram eller andre sosiale medier. Påminnelsen vises i Fjordcut. Den legges aldri på bildet. Låter som bare finnes i biblioteket, låter med volum null og lyd etter siste bilde er utelatt.

### Instagram Reels, YouTube Shorts og TikTok

Velg Mobil 9:16 i eksportvinduet for å lage en lokal MP4-fil på 1080 × 1920 med H.264 og eventuell lyd i AAC. Filmen beholder lengde og bildefrekvens. Dra i tidslinjen under forhåndsvisningen for å sjekke flere steder.

For en bred eller kvadratisk film kan du velge Fyll skjermen eller Tilpass. Eksporten endrer ikke prosjektet. Velg Juster i en mobilkopi for å flytte utsnittet i enkeltklipp og sjekke tekst og lag. Er filmen allerede i 9:16, brukes utsnittene fra spilleren. Velg Prosjekt i eksportvinduet for å styre oppløsning og filformat selv.

### Hvor skal filmen vises?

For YouTube kan du velge H.264 i MP4 og kvaliteten YouTube. Dette lager en lokal fil. 1080p er Full HD og 2160p er 4K UHD. Et stående prosjekt bytter om bredde og høyde. En kvadratisk film bruker kortsiden.

HEVC Main 10 gir 10-biters video. ProRes 422 og HQ i MOV egner seg for videre bearbeiding og krever mer lagringsplass. AV1 og VP9 kan ta lang tid. Du kan også eksportere en GIF uten lyd eller bare lydmiksen.

### Kontroller filen

Lett, normal og skarp forhåndsvisning påvirker bare spilleren. Se den eksporterte filmen i full størrelse. Spill spesielt gjennom de første og siste sekundene, overganger og områder der lyd og tale møtes.

## Hurtigtaster

⌘ er Kommando, ⌥ er Tilvalg og ⇧ er Skift. Klikk i tidslinjen når du er ferdig å skrive i et tekstfelt.

### Prosjekt og bibliotek

| Tast | Handling |
| --- | --- |
| ⌘N / ⌘O | Nytt prosjekt eller åpne et lagret prosjekt |
| ⌘I | Importer filer |
| ⌘F | Søk i biblioteket eller håndboken |
| ⌘S / ⇧⌘S | Lagre eller lagre en kopi |
| ⌥⌘S | Lagre og hente arbeidsversjoner |
| ⌘E | Eksporter filmen eller bare lyden |
| F1 / ⌘/ | Håndbok eller hurtigtaster |

### Avspilling

| Tast | Handling |
| --- | --- |
| Mellomrom | Spill av eller sett på pause |
| J / K / L | Bakover, stopp, fremover. Gjenta J eller L for 2× og 4× |
| ← / → | Ett bilde bakover eller fremover |
| , / . | Ett bilde bakover eller fremover |
| ⇧← / ⇧→ | Hopp ti bilder |
| ↑ / ↓ | Forrige eller neste klippepunkt |
| ⌘← / ⌘→ | Gå til starten eller slutten av filmen |
| I / O / ⌥X | Sett start, sett slutt, fjern tidsrom |
| P / ⇧P | Spill av én gang eller gjenta et utvalg |
| M | Merker og notater |
| ⇧↑ / ⇧↓ | Forrige eller neste merke |

### Klipping

| Tast | Handling |
| --- | --- |
| B / ⌘B | Del ved spillehodet |
| Q / W | Trim starten eller slutten til spillehodet |
| S | Slå av og på festing til klippekanter |
| ⌘-klikk | Velg eller fjern enkeltklipp fra utvalget |
| ⇧-klikk | Velg flere klipp på rad |
| ⌘A / ⇧⌘A | Marker alle ulåste elementer på tidslinjen eller fjern markeringen |
| ⌘C / ⌘X / ⌘V | Kopier, klipp ut eller lim inn |
| ⌘D | Dupliser utvalget |
| ⌥⌘V | Lim inn farger og kamera-LUT |
| ⌘T | Legg til en tittel ved spillehodet |
| Slett | Fjern markerte elementer fra tidslinjen |
| ⌘Z / ⇧⌘Z | Angre eller gjør om |
| + / − / ⌘0 | Zoom inn, ut eller vis hele tidslinjen |

### Visning og farger

| Tast | Handling |
| --- | --- |
| F / Esc | Utvid bildet eller gå tilbake |
| 1 / 2 / 3 | Åpne farger, klipp eller lyd |
| ⇧1 / ⇧2 | Åpne stil eller fargehjul |
| ⇧3 / ⇧4 | Åpne kurver eller maler |
| G | Veksle mellom fargemåling og bibliotek |
| V | Sammenlign med originalfargene |

### Prøv musikk

| Tast | Handling |
| --- | --- |
| U | Åpne eller lukk prøvelytting |
| A / B | Spill nåværende miks eller ny musikk i panelet |
| Enter / Esc | Bruk musikken eller avbryt prøvelyttingen |

### Tilbakemelding

| Tast | Handling |
| --- | --- |
| R / ⇧R | Skriv til agenten eller vis samtalene |
| Høyreklikk | Pek på et bestemt sted i bildet |
| ⌘Enter | Send eller lagre en kommentar |
| ⇧⌘C | Kopier klippreferanse og tid |
