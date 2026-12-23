//! Textes de la vue nodale : une ligne par clé, français / anglais /
//! espagnol / italien. Une brique ou un réglage absent d'ici (nouvelle
//! brique du moteur) s'affiche avec le nom donné par le catalogue.

use serde_json::Value;

use super::model::{Node, NodeSpec};
use crate::i18n::Lang;

type Row = (&'static str, [&'static str; 4]);

const TABLE: &[Row] = &[
    // barre d'outils
    ("add", ["➕ Ajouter", "➕ Add", "➕ Añadir", "➕ Aggiungi"]),
    ("palette", ["Briques", "Nodes", "Nodos", "Nodi"]),
    ("palette_hint", ["clic pour ajouter, ou glisser sur le canevas", "click to add, or drag onto the canvas", "clic para añadir, o arrastrar al lienzo", "clic per aggiungere, o trascina sulla tela"]),
    ("presets", ["Presets", "Presets", "Presets", "Preset"]),
    ("run", ["▶ Exécuter", "▶ Run", "▶ Ejecutar", "▶ Esegui"]),
    ("run_hint", ["Écrire les fichiers (Ctrl+Entrée)", "Write the files (Ctrl+Enter)", "Escribir los archivos (Ctrl+Intro)", "Scrivi i file (Ctrl+Invio)"]),
    ("stop", ["⏹ Arrêter", "⏹ Stop", "⏹ Detener", "⏹ Ferma"]),
    ("force", ["⏹ Forcer l'arrêt", "⏹ Force stop", "⏹ Forzar parada", "⏹ Forza arresto"]),
    ("undo", ["Annuler (Ctrl+Z)", "Undo (Ctrl+Z)", "Deshacer (Ctrl+Z)", "Annulla (Ctrl+Z)"]),
    ("redo", ["Rétablir (Ctrl+Y)", "Redo (Ctrl+Y)", "Rehacer (Ctrl+Y)", "Ripeti (Ctrl+Y)"]),
    ("fit", ["Tout voir (F)", "Fit view (F)", "Ver todo (F)", "Vedi tutto (F)"]),
    ("fit_short", ["Tout voir", "Fit", "Ver todo", "Vedi tutto"]),
    ("arrange", ["Ranger", "Tidy up", "Ordenar", "Riordina"]),
    // presets
    ("file", ["Fichier", "File", "Archivo", "File"]),
    ("new_preset", ["Enregistrer le mien", "Save mine", "Guardar el mío", "Salva il mio"]),
    ("new_preset_hint", ["Garder ce workflow comme preset, avec une icône", "Keep this workflow as a preset, with an icon", "Guardar este flujo como preset, con un icono", "Conserva questo workflow come preset, con un'icona"]),
    ("icon_label", ["Icône", "Icon", "Icono", "Icona"]),
    ("preset_hint", ["clic : charger, tes images restent en place", "click: load, your images stay in place", "clic: cargar, tus imágenes se quedan", "clic: carica, le tue immagini restano"]),
    ("save_as", ["Enregistrer comme preset…", "Save as preset…", "Guardar como preset…", "Salva come preset…"]),
    ("open_file", ["Ouvrir un fichier…", "Open a file…", "Abrir un archivo…", "Apri un file…"]),
    ("save_file", ["Enregistrer dans un fichier…", "Save to a file…", "Guardar en un archivo…", "Salva in un file…"]),
    ("name", ["Nom", "Name", "Nombre", "Nome"]),
    ("description", ["Description", "Description", "Descripción", "Descrizione"]),
    ("save_note", ["Les fichiers chargés ne sont pas gardés dans le preset.", "Loaded files are not kept in the preset.", "Los archivos cargados no se guardan en el preset.", "I file caricati non vengono salvati nel preset."]),
    ("exists", ["Ce preset existe déjà.", "This preset already exists.", "Este preset ya existe.", "Questo preset esiste già."]),
    ("save", ["Enregistrer", "Save", "Guardar", "Salva"]),
    ("no_replace", ["Remplacement impossible ici", "Cannot replace this one", "No se puede reemplazar", "Sostituzione impossibile qui"]),
    ("options", ["⚙ Options", "⚙ Options", "⚙ Opciones", "⚙ Opzioni"]),
    ("language", ["Langue", "Language", "Idioma", "Lingua"]),
    ("theme", ["Thème", "Theme", "Tema", "Tema"]),
    ("dark", ["Foncé", "Dark", "Oscuro", "Scuro"]),
    ("light", ["Clair", "Light", "Claro", "Chiaro"]),
    ("side_panel", ["Panneau de réglages", "Settings panel", "Panel de ajustes", "Pannello impostazioni"]),
    ("panel_auto", ["S'ouvre quand on clique sur une brique", "Opens when a node is clicked", "Se abre al hacer clic en un nodo", "Si apre cliccando su un nodo"]),
    ("panel_fixed", ["Toujours visible", "Always visible", "Siempre visible", "Sempre visibile"]),
    ("how_to", ["Mode d'emploi", "How it works", "Cómo funciona", "Come funziona"]),
    ("help_4", ["Remplacer une brique : glisse-en une autre dessus, attends une demi-seconde, puis relâche.", "Replace a node: drag another one onto it, wait half a second, then release.", "Reemplazar un nodo: arrastra otro encima, espera medio segundo y suelta.", "Sostituire un nodo: trascinane un altro sopra, attendi mezzo secondo e rilascia."]),
    ("close", ["Fermer", "Close", "Cerrar", "Chiudi"]),
    ("resize_hint", ["Tirer pour changer la hauteur, double-clic pour l'ajuster", "Drag to change the height, double-click to fit", "Arrastrar para cambiar la altura, doble clic para ajustar", "Trascina per cambiare l'altezza, doppio clic per adattare"]),
    ("replace", ["Remplacer", "Replace", "Reemplazar", "Sostituisci"]),
    ("cancel", ["Annuler", "Cancel", "Cancelar", "Annulla"]),
    ("delete", ["Supprimer", "Delete", "Eliminar", "Elimina"]),
    ("delete_preset", ["Supprimer ce preset ? Son fichier sera effacé.", "Delete this preset? Its file will be erased.", "¿Eliminar este preset? Se borrará su archivo.", "Eliminare questo preset? Il file verrà cancellato."]),
    ("preset_saved", ["Preset enregistré : ", "Preset saved: ", "Preset guardado: ", "Preset salvato: "]),
    ("preset_deleted", ["Preset supprimé : ", "Preset deleted: ", "Preset eliminado: ", "Preset eliminato: "]),
    ("preset_loaded", ["Workflow chargé : ", "Workflow loaded: ", "Flujo cargado: ", "Workflow caricato: "]),
    ("file_saved", ["Fichier enregistré : ", "File saved: ", "Archivo guardado: ", "File salvato: "]),
    // briques
    ("duplicate", ["Dupliquer (Ctrl+D)", "Duplicate (Ctrl+D)", "Duplicar (Ctrl+D)", "Duplica (Ctrl+D)"]),
    ("remove", ["Supprimer (Suppr)", "Delete (Del)", "Eliminar (Supr)", "Elimina (Canc)"]),
    ("extract", ["✨ Lancer l'IA", "✨ Run AI", "✨ Lanzar IA", "✨ Avvia IA"]),
    ("extract_hint", ["Lancer le calcul IA pour voir le résultat", "Run the AI step to see the result", "Lanzar el cálculo IA para ver el resultado", "Avvia il calcolo IA per vedere il risultato"]),
    ("waiting", ["en attente de l'IA", "waiting for the AI step", "esperando a la IA", "in attesa dell'IA"]),
    ("working", ["calcul en cours…", "working…", "calculando…", "elaborazione…"]),
    ("downloading", ["téléchargement du modèle…", "downloading the model…", "descargando el modelo…", "download del modello…"]),
    ("drop_here", ["dépose une image", "drop an image", "suelta una imagen", "trascina un'immagine"]),
    ("no_input", ["rien à montrer", "nothing to show", "nada que mostrar", "niente da mostrare"]),
    ("failed", ["échec", "failed", "error", "errore"]),
    // panneau
    ("workflow", ["Workflow", "Workflow", "Flujo", "Workflow"]),
    ("help_1", ["Glisse des images dans la fenêtre pour les charger.", "Drop images on the window to load them.", "Suelta imágenes en la ventana para cargarlas.", "Trascina immagini nella finestra per caricarle."]),
    ("help_2", ["Tire un lien depuis un rond vers une autre brique, ou dans le vide pour en ajouter une.", "Drag a link from a dot to another node, or to empty space to add one.", "Arrastra un enlace desde un punto a otro nodo, o al vacío para añadir uno.", "Trascina un collegamento da un punto a un altro nodo, o nel vuoto per aggiungerne uno."]),
    ("help_3", ["Molette : zoom. Glisser le fond : se déplacer. Clic droit : ajouter une brique.", "Wheel: zoom. Drag the background: pan. Right-click: add a node.", "Rueda: zoom. Arrastrar el fondo: mover. Clic derecho: añadir un nodo.", "Rotella: zoom. Trascina lo sfondo: sposta. Clic destro: aggiungi un nodo."]),
    ("problems", ["À corriger", "To fix", "Por corregir", "Da correggere"]),
    ("all_good", ["✓ Prêt à exécuter", "✓ Ready to run", "✓ Listo para ejecutar", "✓ Pronto per l'esecuzione"]),
    ("files", ["fichiers", "files", "archivos", "file"]),
    ("add_files", ["Ajouter des images…", "Add images…", "Añadir imágenes…", "Aggiungi immagini…"]),
    ("clear", ["Vider", "Clear", "Vaciar", "Svuota"]),
    ("shown_file", ["Image montrée dans les aperçus. Toutes sont traitées à l'exécution.", "Image shown in the previews. All of them are processed on run.", "Imagen mostrada en las vistas previas. Todas se procesan al ejecutar.", "Immagine mostrata nelle anteprime. Tutte vengono elaborate all'esecuzione."]),
    ("remove_file", ["Retirer", "Remove", "Quitar", "Rimuovi"]),
    ("auto", ["automatique", "automatic", "automático", "automatico"]),
    ("pick", ["Pipette", "Pick", "Cuentagotas", "Contagocce"]),
    ("pick_hint", ["Clique sur la couleur du fond dans l'image.", "Click the background colour in the image.", "Haz clic en el color de fondo en la imagen.", "Fai clic sul colore di sfondo nell'immagine."]),
    ("rect_hint", ["Trace le rectangle à garder sur l'image (Maj : carré).", "Draw the rectangle to keep on the image (Shift: square).", "Dibuja el rectángulo a conservar en la imagen (Mayús: cuadrado).", "Disegna il rettangolo da mantenere sull'immagine (Maiusc: quadrato)."]),
    ("no_rect", ["Image entière", "Whole image", "Imagen completa", "Immagine intera"]),
    ("next_to_source", ["à côté de l'image source", "next to the source image", "junto a la imagen de origen", "accanto all'immagine di origine"]),
    ("other", ["autre…", "other…", "otro…", "altro…"]),
    // retours
    ("engine_wait", ["Démarrage du moteur…", "Starting the engine…", "Iniciando el motor…", "Avvio del motore…"]),
    ("engine_reset", ["Le moteur a été relancé.", "The engine was restarted.", "El motor se ha reiniciado.", "Il motore è stato riavviato."]),
    ("loaded_one", ["Image chargée : ", "Image loaded: ", "Imagen cargada: ", "Immagine caricata: "]),
    ("loaded_many", ["Images chargées : ", "Images loaded: ", "Imágenes cargadas: ", "Immagini caricate: "]),
    ("ignored", ["Format non pris en charge : ", "Unsupported format: ", "Formato no compatible: ", "Formato non supportato: "]),
    ("bad_workflow", ["Workflow illisible : ", "Unreadable workflow: ", "Flujo ilegible: ", "Workflow illeggibile: "]),
    ("running", ["Exécution", "Running", "Ejecutando", "Esecuzione"]),
    ("stopping", ["Arrêt demandé : la brique en cours se termine.", "Stopping: the current node is finishing.", "Deteniendo: el nodo en curso termina.", "Arresto richiesto: il nodo in corso termina."]),
    ("stopped", ["Exécution arrêtée.", "Run stopped.", "Ejecución detenida.", "Esecuzione fermata."]),
    ("written", ["fichier(s) écrit(s)", "file(s) written", "archivo(s) escrito(s)", "file scritti"]),
    ("images_failed", ["image(s) en échec", "image(s) failed", "imagen(es) con error", "immagini con errore"]),
    ("refuse_same", ["Une brique ne peut pas se relier à elle-même.", "A node cannot link to itself.", "Un nodo no puede enlazarse consigo mismo.", "Un nodo non può collegarsi a sé stesso."]),
    ("refuse_loop", ["Lien refusé : il créerait une boucle.", "Link refused: it would create a loop.", "Enlace rechazado: crearía un bucle.", "Collegamento rifiutato: creerebbe un ciclo."]),
    ("refuse_type", ["Lien refusé : ces deux points ne vont pas ensemble.", "Link refused: these two dots do not match.", "Enlace rechazado: estos dos puntos no son compatibles.", "Collegamento rifiutato: questi due punti non sono compatibili."]),
    // briques du moteur
    ("load", ["Charger", "Load", "Cargar", "Carica"]),
    ("matte", ["Détourer", "Cut out", "Recortar", "Scontorna"]),
    ("matte.help", ["Rend le fond transparent : par sa couleur (simple), ou en isolant le sujet avec un modèle IA, sur ta machine.", "Makes the background transparent: by its colour (simple), or by isolating the subject with an AI model, on your machine.", "Hace transparente el fondo: por su color (simple), o aislando el sujeto con un modelo IA, en tu equipo.", "Rende trasparente lo sfondo: in base al colore (semplice), o isolando il soggetto con un modello IA, sul tuo computer."]),
    ("note", ["Note", "Note", "Nota", "Nota"]),
    ("note.help", ["Un texte posé sur le canevas, pour se souvenir de quelque chose.", "A text on the canvas, to remember something.", "Un texto en el lienzo, para recordar algo.", "Un testo sulla tela, per ricordare qualcosa."]),
    ("note_empty", ["Clique pour écrire…", "Click to write…", "Haz clic para escribir…", "Fai clic per scrivere…"]),
    ("resize", ["Taille", "Size", "Tamaño", "Dimensione"]),
    ("crop", ["Recadrer", "Crop", "Encuadrar", "Ritaglia"]),
    ("save.title", ["Enregistrer : image", "Save: image", "Guardar: imagen", "Salva: immagine"]),
    ("save_icon", ["Enregistrer : icône", "Save: icon", "Guardar: icono", "Salva: icona"]),
    ("load.help", ["Une ou plusieurs images. Le workflow est exécuté une fois par image.", "One or several images. The workflow runs once per image.", "Una o varias imágenes. El flujo se ejecuta una vez por imagen.", "Una o più immagini. Il workflow viene eseguito una volta per immagine."]),
    ("resize.help", ["Réduit ou agrandit l'image sans la déformer. Pour agrandir beaucoup, choisis la méthode IA.", "Shrinks or enlarges the image without distorting it. To enlarge a lot, pick the AI method.", "Reduce o amplía la imagen sin deformarla. Para ampliar mucho, elige el método IA.", "Riduce o ingrandisce l'immagine senza deformarla. Per ingrandire molto, scegli il metodo IA."]),
    ("crop.help", ["Retire les bords transparents, ou garde un rectangle.", "Trims transparent edges, or keeps a rectangle.", "Quita los bordes transparentes o conserva un rectángulo.", "Rimuove i bordi trasparenti o mantiene un rettangolo."]),
    ("save.help", ["Écrit l'image dans un fichier. L'image d'origine n'est jamais remplacée.", "Writes the image to a file. The original image is never overwritten.", "Escribe la imagen en un archivo. La imagen original nunca se reemplaza.", "Scrive l'immagine in un file. L'immagine originale non viene mai sostituita."]),
    ("save_icon.help", ["Écrit des icônes pour Windows, macOS et Linux. Une image de plus de 1024 px est d'abord réduite.", "Writes icons for Windows, macOS and Linux. An image larger than 1024 px is downscaled first.", "Escribe iconos para Windows, macOS y Linux. Una imagen de más de 1024 px se reduce primero.", "Scrive icone per Windows, macOS e Linux. Un'immagine oltre 1024 px viene prima ridotta."]),
    // réglages
    ("paths", ["Images", "Images", "Imágenes", "Immagini"]),
    ("mode", ["Mode", "Mode", "Modo", "Modalità"]),
    ("percent", ["Pourcentage", "Percentage", "Porcentaje", "Percentuale"]),
    ("max_side", ["Plus grand côté (px)", "Longest side (px)", "Lado mayor (px)", "Lato maggiore (px)"]),
    ("exact", ["Dimensions exactes", "Exact size", "Tamaño exacto", "Dimensioni esatte"]),
    ("width", ["Largeur (px)", "Width (px)", "Ancho (px)", "Larghezza (px)"]),
    ("height", ["Hauteur (px)", "Height (px)", "Alto (px)", "Altezza (px)"]),
    ("fit_param", ["Ajustement", "Fit", "Ajuste", "Adattamento"]),
    ("fit_value", ["Image entière", "Whole image", "Imagen completa", "Immagine intera"]),
    ("fill", ["Remplir", "Fill", "Rellenar", "Riempi"]),
    ("filter", ["Lissage", "Resampling", "Suavizado", "Ricampionamento"]),
    ("nearest", ["aucun (pixel art)", "none (pixel art)", "ninguno (pixel art)", "nessuno (pixel art)"]),
    ("color", ["Couleur du fond", "Background colour", "Color del fondo", "Colore di sfondo"]),
    ("matte.tolerance", ["Tolérance", "Tolerance", "Tolerancia", "Tolleranza"]),
    ("ai_short", ["IA", "AI", "IA", "IA"]),
    ("method", ["Méthode", "Method", "Método", "Metodo"]),
    ("simple", ["Simple : fond uni", "Simple: solid background", "Simple: fondo liso", "Semplice: sfondo uniforme"]),
    ("matte.ai", ["IA : n'importe quel fond", "AI: any background", "IA: cualquier fondo", "IA: qualsiasi sfondo"]),
    ("resize.filter_value", ["Classique", "Classic", "Clásico", "Classico"]),
    ("resize.ai", ["IA : invente des détails", "AI: adds detail", "IA: inventa detalles", "IA: inventa dettagli"]),
    ("4x-ClearRealityV1", ["ClearReality ×4 : très rapide", "ClearReality ×4: very fast", "ClearReality ×4: muy rápido", "ClearReality ×4: molto veloce"]),
    ("RealESRGAN_x4", ["Real-ESRGAN ×4 : lisse, photos abîmées", "Real-ESRGAN ×4: smooth, damaged photos", "Real-ESRGAN ×4: suave, fotos dañadas", "Real-ESRGAN ×4: morbido, foto rovinate"]),
    ("RealESRGAN_x2plus", ["Real-ESRGAN ×2 : petit agrandissement", "Real-ESRGAN ×2: small enlargement", "Real-ESRGAN ×2: ampliación pequeña", "Real-ESRGAN ×2: piccolo ingrandimento"]),
    ("4x-UltraSharp", ["UltraSharp ×4 : détails très nets", "UltraSharp ×4: very sharp detail", "UltraSharp ×4: detalles muy nítidos", "UltraSharp ×4: dettagli molto nitidi"]),
    ("4x_foolhardy_Remacri", ["Remacri ×4 : photo naturelle", "Remacri ×4: natural photo", "Remacri ×4: foto natural", "Remacri ×4: foto naturale"]),
    ("4x-AnimeSharp", ["AnimeSharp ×4 : dessins, logos, texte", "AnimeSharp ×4: drawings, logos, text", "AnimeSharp ×4: dibujos, logos, texto", "AnimeSharp ×4: disegni, loghi, testo"]),
    ("4xNomosWebPhoto_RealPLKSR", ["Nomos WebPhoto ×4 : photos du web", "Nomos WebPhoto ×4: web photos", "Nomos WebPhoto ×4: fotos de la web", "Nomos WebPhoto ×4: foto dal web"]),
    ("no_model", ["Aucun modèle d'agrandissement installé. Les fichiers .onnx vont dans le dossier .pov-nodes/upscalers de ton dossier personnel (voir le README).", "No upscale model installed. The .onnx files go into the .pov-nodes/upscalers folder of your home folder (see the README).", "Ningún modelo de ampliación instalado. Los archivos .onnx van en la carpeta .pov-nodes/upscalers de tu carpeta personal (ver el README).", "Nessun modello di ingrandimento installato. I file .onnx vanno nella cartella .pov-nodes/upscalers della tua cartella personale (vedi il README)."]),
    ("missing_model", ["modèle d'agrandissement non installé", "upscale model not installed", "modelo de ampliación no instalado", "modello di ingrandimento non installato"]),
    ("upscale_not_needed", ["l'image est déjà assez grande : le modèle IA n'a pas servi", "the image is already large enough: the AI model was not used", "la imagen ya es bastante grande: no se usó el modelo IA", "l'immagine è già abbastanza grande: il modello IA non è servito"]),
    ("text", ["Texte", "Text", "Texto", "Testo"]),
    ("crop.tolerance", ["Tolérance alpha", "Alpha tolerance", "Tolerancia alfa", "Tolleranza alfa"]),
    ("erode", ["Rogner le contour (px)", "Trim the outline (px)", "Recortar el contorno (px)", "Riduci il contorno (px)"]),
    ("feather", ["Adoucir le bord (px)", "Feather the edge (px)", "Suavizar el borde (px)", "Sfuma il bordo (px)"]),
    ("model", ["Modèle", "Model", "Modelo", "Modello"]),
    ("gpu", ["Accélération GPU", "GPU acceleration", "Aceleración GPU", "Accelerazione GPU"]),
    ("padding", ["Marge (px)", "Margin (px)", "Margen (px)", "Margine (px)"]),
    ("rect", ["Rectangle gardé", "Kept rectangle", "Rectángulo conservado", "Rettangolo mantenuto"]),
    ("crop.auto", ["Bords transparents", "Transparent edges", "Bordes transparentes", "Bordi trasparenti"]),
    ("manual", ["Rectangle", "Rectangle", "Rectángulo", "Rettangolo"]),
    ("none", ["Aucun", "None", "Ninguno", "Nessuno"]),
    ("formats", ["Formats", "Formats", "Formatos", "Formati"]),
    ("ico", ["Icône Windows (.ico)", "Windows icon (.ico)", "Icono Windows (.ico)", "Icona Windows (.ico)"]),
    ("icns", ["Icône macOS (.icns)", "macOS icon (.icns)", "Icono macOS (.icns)", "Icona macOS (.icns)"]),
    ("hicolor", ["Jeu d'icônes Linux", "Linux icon set", "Conjunto de iconos Linux", "Set di icone Linux"]),
    ("format", ["Format", "Format", "Formato", "Formato"]),
    ("save.auto", ["Automatique : PNG si transparence, sinon JPEG", "Automatic: PNG if transparent, else JPEG", "Automático: PNG si hay transparencia, si no JPEG", "Automatico: PNG se c'è trasparenza, altrimenti JPEG"]),
    ("save.png", ["PNG", "PNG", "PNG", "PNG"]),
    ("jpeg", ["JPEG", "JPEG", "JPEG", "JPEG"]),
    ("webp", ["WebP", "WebP", "WebP", "WebP"]),
    ("quality", ["Qualité", "Quality", "Calidad", "Qualità"]),
    ("save_icon.name", ["Nom ({stem} = nom de l'image)", "Name ({stem} = image name)", "Nombre ({stem} = nombre de la imagen)", "Nome ({stem} = nome dell'immagine)"]),
    ("icon_downscaled", ["image réduite à 1024 px : une icône ne va pas au-delà", "image downscaled to 1024 px: an icon never goes beyond", "imagen reducida a 1024 px: un icono no va más allá", "immagine ridotta a 1024 px: un'icona non va oltre"]),
    ("jpeg_flattened", ["le JPEG n'a pas de transparence : les zones transparentes deviennent blanches", "JPEG has no transparency: transparent areas turn white", "JPEG no tiene transparencia: las zonas transparentes se vuelven blancas", "JPEG non ha trasparenza: le aree trasparenti diventano bianche"]),
    ("source_kept", ["l'image d'origine n'est pas remplacée : « -2 » est ajouté au nom", "the original image is not overwritten: \"-2\" is added to the name", "la imagen original no se reemplaza: se añade «-2» al nombre", "l'immagine originale non viene sostituita: «-2» è aggiunto al nome"]),
    ("ico_sizes_skipped", ["les tailles ICO plus grandes que l'image ne seront pas écrites", "ICO sizes larger than the image will not be written", "los tamaños ICO mayores que la imagen no se escribirán", "le dimensioni ICO maggiori dell'immagine non verranno scritte"]),
    ("crop_noop", ["recadrage sans effet : aucune zone transparente", "crop has no effect: no transparent area", "encuadre sin efecto: ninguna zona transparente", "ritaglio senza effetto: nessuna area trasparente"]),
    ("png_square", ["PNG carré", "Square PNG", "PNG cuadrado", "PNG quadrato"]),
    ("dir", ["Dossier", "Folder", "Carpeta", "Cartella"]),
    ("save.name", ["Nom ({stem} = nom de l'image)", "Name ({stem} = image name)", "Nombre ({stem} = nombre de la imagen)", "Nome ({stem} = nome dell'immagine)"]),
    ("size", ["Taille des icônes (px)", "Icon size (px)", "Tamaño de los iconos (px)", "Dimensione delle icone (px)"]),
    // constats de validation (le français vient du moteur, plus précis)
    ("missing_input", ["entrée non reliée", "input not linked", "entrada sin enlazar", "ingresso non collegato"]),
    ("no_source", ["aucune brique Charger", "no Load node", "falta un nodo Cargar", "manca un nodo Carica"]),
    ("no_sink", ["aucune brique Enregistrer", "no Save node", "falta un nodo Guardar", "manca un nodo Salva"]),
    ("empty_paths", ["aucune image à charger", "no image to load", "ninguna imagen que cargar", "nessuna immagine da caricare"]),
    ("no_formats", ["aucun format à écrire", "no format to write", "ningún formato que escribir", "nessun formato da scrivere"]),
    ("missing_file", ["fichier introuvable", "file not found", "archivo no encontrado", "file non trovato"]),
    ("dead_end", ["sortie inutilisée", "unused output", "salida sin usar", "uscita inutilizzata"]),
    ("crop_before_matte", ["recadrage avant le détourage : il ne verra pas la transparence", "crop placed before the cut-out: it will not see the transparency", "encuadre antes del recorte: no verá la transparencia", "ritaglio prima dello scontorno: non vedrà la trasparenza"]),
    ("matte_after_downscale", ["détourage après une réduction : contour moins précis", "cut-out after a downscale: less precise outline", "recorte tras una reducción: contorno menos preciso", "scontorno dopo una riduzione: contorno meno preciso"]),
    ("downscale_then_upscale", ["agrandissement après une réduction : détails perdus", "enlarging after a downscale: lost detail", "ampliación tras una reducción: detalle perdido", "ingrandimento dopo una riduzione: dettagli persi"]),
    ("manual_without_rect", ["aucun rectangle tracé : l'image reste entière", "no rectangle drawn: the image stays whole", "sin rectángulo: la imagen queda completa", "nessun rettangolo: l'immagine resta intera"]),
    ("manual_rect_multi", ["même rectangle pour toutes les images", "same rectangle for every image", "mismo rectángulo para todas las imágenes", "stesso rettangolo per tutte le immagini"]),
    ("ico_size_capped", ["un ICO s'arrête à 256 px", "an ICO stops at 256 px", "un ICO llega como máximo a 256 px", "un ICO si ferma a 256 px"]),
    ("same_output", ["écrit les mêmes fichiers qu'une autre brique", "writes the same files as another node", "escribe los mismos archivos que otro nodo", "scrive gli stessi file di un altro nodo"]),
];

fn find(lang: Lang, key: &str) -> Option<&'static str> {
    let column = match lang {
        Lang::Fr => 0,
        Lang::En => 1,
        Lang::Es => 2,
        Lang::It => 3,
    };
    TABLE.iter().find(|(k, _)| *k == key).map(|(_, t)| t[column])
}

/// Texte d'une clé de l'interface.
pub fn t(lang: Lang, key: &'static str) -> &'static str {
    find(lang, key).unwrap_or(key)
}

pub fn node_title(lang: Lang, spec: &NodeSpec) -> String {
    find(lang, &format!("{}.title", spec.type_))
        .or_else(|| find(lang, &spec.type_))
        .unwrap_or(&spec.title)
        .to_string()
}

pub fn node_help(lang: Lang, spec: &NodeSpec) -> String {
    find(lang, &format!("{}.help", spec.type_))
        .unwrap_or(&spec.help)
        .to_string()
}

/// Nom d'un réglage : « brique.reglage », puis « reglage ».
pub fn param_label(lang: Lang, type_: &str, name: &str) -> String {
    if name == "fit" {
        return t(lang, "fit_param").to_string();
    }
    find(lang, &format!("{type_}.{name}"))
        .or_else(|| find(lang, name))
        .map_or_else(|| name.replace('_', " "), str::to_string)
}

/// Nom d'une valeur de liste.
pub fn choice_label(lang: Lang, type_: &str, value: &str) -> String {
    if value == "fit" {
        return t(lang, "fit_value").to_string();
    }
    if type_ == "matte" && value != "simple" && value != "ai" {
        return crate::i18n::model_label(crate::i18n::strings(lang), value).to_string();
    }
    if type_ == "resize" && value == "filter" {
        return t(lang, "resize.filter_value").to_string();
    }
    find(lang, &format!("{type_}.{value}"))
        .or_else(|| find(lang, value))
        .unwrap_or(value)
        .to_string()
}

/// Constat du moteur dans la langue de l'interface.
pub fn issue(lang: Lang, code: &str, message: &str) -> String {
    match lang {
        Lang::Fr => message.to_string(),
        _ => find(lang, code).unwrap_or(message).to_string(),
    }
}

pub fn file_name(path: &str) -> String {
    std::path::Path::new(path)
        .file_name()
        .map_or_else(|| path.to_string(), |f| f.to_string_lossy().to_string())
}

/// Réglage principal d'une brique, en une ligne (sous son image).
pub fn summary(lang: Lang, node: &Node, spec: &NodeSpec) -> String {
    let get = |name: &str| spec.param(name).map(|p| node.value(p)).unwrap_or(Value::Null);
    let text = |name: &str| match get(name) {
        Value::String(s) => s,
        Value::Null => String::new(),
        v => v.to_string(),
    };
    match node.type_.as_str() {
        "load" => match node.paths().as_slice() {
            [] => t(lang, "drop_here").to_string(),
            [one] => file_name(one),
            many => format!("{} {}", many.len(), t(lang, "files")),
        },
        "resize" => {
            let size = match text("mode").as_str() {
                "percent" => format!("{} %", text("percent")),
                "max_side" => format!("≤ {} px", text("max_side")),
                _ => format!("{} × {} px", text("width"), text("height")),
            };
            if text("method") == "ai" {
                let model = choice_label(lang, "resize", &text("model"));
                let short = model.split(" : ").next().unwrap_or(&model);
                format!("{size} · {}", short.split(": ").next().unwrap_or(short))
            } else {
                size
            }
        }
        "matte" if text("method") == "ai" => format!("{} · {}", t(lang, "ai_short"), text("model")),
        "crop" => choice_label(lang, "crop", &text("mode")),
        "matte" => match get("color") {
            Value::Array(c) => format!(
                "#{}",
                c.iter()
                    .map(|x| format!("{:02x}", x.as_u64().unwrap_or(0)))
                    .collect::<String>()
            ),
            Value::String(s) if s == "auto" => t(lang, "auto").to_string(),
            Value::String(s) => format!("#{}", s.trim_start_matches('#')),
            _ => String::new(),
        },
        "save" => match text("format").as_str() {
            "auto" => t(lang, "auto").to_string(),
            other => other.to_uppercase(),
        },
        "save_icon" => get("formats")
            .as_array()
            .map(|f| f.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "))
            .unwrap_or_default(),
        _ => spec.params.first().map(|p| text(&p.name)).unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Toute clé demandée dans le code existe, et aucune ligne n'est double
    /// (la seconde serait ignorée en silence).
    #[test]
    fn keys_exist_once() {
        let sources = [
            include_str!("mod.rs"),
            include_str!("canvas.rs"),
            include_str!("inspector.rs"),
            include_str!("text.rs"),
            include_str!("../app.rs"),
        ];
        let mut seen = 0;
        for src in sources {
            for part in src.split("t(lang, \"").skip(1) {
                let key = part.split('"').next().unwrap();
                assert!(find(Lang::Fr, key).is_some(), "clé absente : {key}");
                seen += 1;
            }
        }
        assert!(seen > 40, "{seen}");
        for (i, (key, texts)) in TABLE.iter().enumerate() {
            assert!(texts.iter().all(|t| !t.is_empty()), "{key}");
            let same = TABLE[i + 1..].iter().find(|(k, _)| k == key);
            assert!(same.is_none_or(|(_, other)| other == texts), "double : {key}");
        }
    }
}
