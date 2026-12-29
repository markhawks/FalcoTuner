# Falco Studio · Falco Tuner

**Specifica di sviluppo per Claude Code · v1.0 · Fedora / PipeWire**

> Il bassista apre Tuner, pizzica la quarta corda e vede subito se deve salire o scendere. In pedaliera preme una volta per accordare in silenzio e una seconda volta per tornare a suonare con gli stessi effetti.

## 1. Incarico

Realizza una prima versione funzionante per basso a quattro corde e chitarra a sei corde. Consegna un’app autonoma e un modulo pedale riutilizzabile, entrambi basati sullo stesso motore. Se la pedaliera di Falco Effects ancora non esiste, dimostra il pedale con un piccolo host di prova eseguibile. Rimanda la pedaliera completa, gli effetti e il metronomo a progetti separati.

Prima di scrivere codice, leggi le istruzioni del repository e verifica quali componenti di Falco Mixer e Falco Recorder sono disponibili. Riusa toolkit, stile, convenzioni di build e integrazione audio compatibili. Se i sorgenti della suite mancano, documenta le scelte locali e procedi con un progetto indipendente. Evita modifiche ai progetti fratelli. Descrivi brevemente il piano, poi implementa, compila e testa.

## 2. Due esperienze, un solo accordatore

| Funzione | App autonoma | Pedale virtuale |
|---|---|---|
| Sorgente | Una porta di cattura PipeWire scelta dall’utente | Segnale pulito fornito dall’host |
| Avvio | Ascolto automatico con ingresso valido | Bypass, audio passante |
| Comando a pedale | Assente | Pulsante a scatto con spia e stato testuale |
| Durante l’accordatura | Osserva il segnale senza cambiarne il percorso | Continua l’analisi e silenzia l’uscita della catena selezionata |
| Fine | Chiudi e libera le risorse | Seconda pressione, ripristino del percorso precedente |

L’app deve funzionare anche a Mixer e Recorder chiusi. Non creare un ritorno audio aggiuntivo. In modalità pedale, nascondere la finestra non equivale a disattivare il pedale. Lo stato appartiene all’host e deve rimanere visibile sulla pedaliera.

## 3. Strumenti e accordature

Mostra le corde dalla più grave alla più acuta. Le sigle usano la notazione scientifica con A4 a 440 Hz.

| Strumento | E Standard | Drop D | D Standard |
|---|---|---|---|
| BASS | E1 A1 D2 G2 | D1 A1 D2 G2 | D1 G1 C2 F2 |
| GUITAR | E2 A2 D3 G3 B3 E4 | D2 A2 D3 G3 B3 E4 | D2 G2 C3 F3 A3 D4 |

**Scelta proposta per la prima versione.** Mostra E Standard, Drop D e Chromatic. Rendi disponibile anche D Standard tra i preset opzionali, perché il musicista usa spesso tutte le corde un tono sotto. Drop D abbassa soltanto la corda più grave. Mostra la sequenza delle corde quando si seleziona un preset, così la differenza è evidente.

- In modalità guidata mostra la corda obiettivo, la nota attesa e lo scostamento. Numera la corda più grave 4 sul basso e 6 sulla chitarra. Offri il riconoscimento automatico e la possibilità di fissare una corda cliccandola. Una corda fissata rimane il riferimento anche oltre ±50 cent.
- In Chromatic riconosci tutte le dodici note e mostra quella più vicina con la sua ottava. Mantieni visibile lo strumento. Non forzare l’aggancio alle sole corde a vuoto.
- Calcola i cent con `1200 * log2(f_rilevata / f_obiettivo)` per frequenze valide. Valore negativo significa calante, positivo crescente. Se la scala grafica satura, conserva il valore numerico reale.

## 4. Display

Prendi come riferimento la leggibilità del display BOSS TU-02. Mantieni colori, caratteri e finiture coerenti con Falco Studio. Evita la riproduzione del guscio fisico.

1. In alto mostra ingresso attivo e accordatura. Bastano due selettori compatti.
2. Al centro metti la nota molto grande, l’ottava più piccola e un arco graduato da −50 a +50 cent con indice centrale ben marcato.
3. Sotto mostra cent con segno e un’indicazione leggibile anche senza colore. Usa verde per la conferma stabile e frecce per suggerire in quale direzione correggere.
4. Sul fianco destro scrivi **BASS** o **GUITAR** in verticale. Il selettore cambia strumento. Una piccola paletta con quattro o sei meccaniche è facoltativa.
5. Solo nel pedale aggiungi in basso un footswitch rotondo con spia, azionabile anche da tastiera. Mostra **BYPASS** o **TUNE · MUTE**. Una pressione produce una sola transizione, anche tenendo premuto il tasto.

Con segnale assente azzera l’indicazione dopo una breve attesa. Distingui silenzio, ingresso scollegato e segnale instabile. Evita di lasciare una conferma verde riferita alla nota precedente. Verifica leggibilità su notebook Fedora con GNOME e Wayland.

## 5. Ingressi e persistenza

Caso di prova principale con M-Audio M-Track Duo, basso su Input 1 e chitarra su Input 2. Queste associazioni sono configurabili. Mostra i nomi reali delle porte e consenti alias. Se il dispositivo espone una coppia stereo, seleziona il singolo canale senza sommare L e R. Analizza una sola linea alla volta.

Ricorda localmente tramite XDG l’ultimo ingresso e, per ciascuna porta, alias, strumento e preset. Usa identificatori persistenti quando disponibili. Evita gli ID numerici temporanei del grafo. Al cambio di linea svuota i campioni e lo stato del rilevatore. Se la sorgente manca, mostra la selezione e attendi la riconnessione. Evita il passaggio automatico al microfono del notebook.

## 6. Pedale e accordatura silenziosa

Il pulsante controlla due funzioni coordinate. Il rilevatore riceve una copia del segnale prima di distorsione e chorus. L’host applica il mute a valle degli effetti sulla sola catena dello strumento, prima del mix comune. Così anche le code già presenti vengono silenziate durante l’accordatura.

| Evento | Analisi | Uscita della catena |
|---|---|---|
| Inserimento in pedaliera | Ferma | Invariata |
| Prima pressione | Attiva sul segnale pulito | Rampa breve verso zero |
| Seconda pressione | Ferma | Rampa verso il livello consentito dal Mixer |
| Rimozione del modulo | Rilasciata | Rimosso solo il mute richiesto dal Tuner |

Usa un fattore di guadagno dedicato, separato da fader e mute utente. Se il canale era già muto o viene silenziato durante l’accordatura, deve restare muto. Conserva parametri e stato degli effetti. Non interrompere basi, altre linee o master. Una registrazione prelevata a monte continua a ricevere il segnale. Una presa a valle riceve il silenzio.

**Limite da esplicitare.** Un pedale inserito solo all’inizio della catena non controlla le code degli effetti successivi. L’host di prova deve includere il punto di mute finale. Eventuali percorsi paralleli esterni e il monitoraggio diretto hardware della M-Track restano indipendenti. Segnalalo nella guida se lo strumento si sente ancora.

## 7. Motore e tempo reale

Separa quattro responsabilità con interfacce testabili.

- **Motore** — riceve campioni mono e sample rate effettivo. Restituisce frequenza, attendibilità e validità della misura. Nessuna dipendenza dalla GUI o da PipeWire.
- **Logica musicale** — associa frequenza, preset e corda, calcola i cent e stabilizza la lettura.
- **Adattatori** — il client PipeWire gestisce la cattura autonoma. Il modulo pedale riceve buffer e comandi dall’host. Valuta LV2 in seguito, senza vincolare il motore al formato.
- **Vista condivisa** — visualizza l’ultima misura valida. I controlli specifici dipendono dalla modalità.

Prova un rilevatore monofonico come YIN. Verifica soprattutto D1 a circa 36,71 Hz ed E1 a circa 41,20 Hz con armoniche forti. A 48 kHz un periodo di D1 occupa circa 1.308 campioni. Accumula più blocchi in un buffer preallocato. Come punto di partenza prova finestre sovrapposte di 4.096–8.192 campioni e misura il compromesso tra stabilità e velocità.

Nella callback audio evita allocazioni, lock bloccanti, accessi a disco, log e chiamate alla GUI. Sposta l’analisi su un worker con coda limitata. In sovraccarico scarta le misure obsolete. L’audio passante non deve attendere la finestra di analisi. Non cambiare quantum o sample rate globali.

Valori iniziali da collaudare: ingresso in verde entro ±3 cent per 100 ms, uscita oltre ±5 cent, cancellazione dopo circa 350 ms di silenzio e rampa di mute di 5 ms. Questi parametri sono proposte da tarare con strumenti reali.

## 8. Collaudo e criteri di accettazione

Automatizza i test riproducibili. Usa segnali sintetici e riporta separatamente le prove che richiedono hardware.

| Prova | Risultato atteso |
|---|---|
| Tutte le corde della tabella a 44,1 e 48 kHz | Nota e ottava corrette. Errore massimo proposto di 2 cent su sinusoidi stabili dopo l’assestamento |
| D1 ed E1 con seconda armonica forte e fondamentale presente | Nessun salto persistente all’ottava superiore |
| Segnali a −20, 0 e +20 cent | Segno e direzione corretti. Verde stabile solo al centro |
| Stesso D1 su basso Drop D e D Standard | Quarta corda corretta in entrambi. Terza attesa rispettivamente A1 e G1 |
| Chromatic e corda fissata | La cromatica segue la nota più vicina. La corda fissata mantiene il riferimento |
| Silenzio, rumore, cambio porta e scollegamento USB | Nessuna nota residua o commutazione indesiderata |
| Due ingressi con frequenze diverse | Solo la linea scelta influenza la misura. Il cambio recupera il preset corretto |
| Bypass e mute con coda simulata e base indipendente | Bypass trasparente. Dopo la rampa la sola catena interessata è a zero. La base resta invariata |
| Mute utente e rimozione durante TUNE | Nessuna riattivazione involontaria del canale |
| Fedora, 48 kHz, quantum 128, Mixer e Recorder attivi | Misura tempo di aggancio, CPU e variazione degli xrun rispetto alla prova senza Tuner |

## 9. Consegna richiesta a Claude Code

Procedi per incrementi verificabili. Parti dal motore e dai test, integra l’app PipeWire, quindi implementa il pedale e l’host di prova. Concludi con una verifica dei due percorsi.

- Fornisci sorgenti, test e istruzioni riproducibili per dipendenze Fedora, build, avvio dell’app e avvio del pedale di prova.
- Documenta l’interfaccia tra host e pedale, il punto di prelievo audio e il punto di mute. Segui le convenzioni RPM della suite se disponibili.
- Allega schermate delle due modalità se l’ambiente grafico lo consente.
- Nel riepilogo indica file modificati, comandi realmente eseguiti, risultati misurati e verifiche ancora da fare sulla M-Track Duo. Distingui sempre una prova simulata da un collaudo hardware.
