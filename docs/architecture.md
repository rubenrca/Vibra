# Arquitectura del workspace

Vibra separa el estado persistente, los adaptadores del sistema y la coordinación
GPUI. Los módulos de una misma vista comparten su estado; no mantienen una copia
independiente del workspace.

## Responsabilidades

- `src/domain/workspace`: proyectos, tabs, panes, selección, geometría y migraciones.
- `src/domain/work_items.rs`: tareas externas, filtros, detalle remoto y marcas de
  lectura. `src/infrastructure/work_items` contiene el conector de GitHub,
  consultas acotadas, comentarios, acciones de PR y preparación del contexto para
  terminales; las credenciales no pasan por los argumentos del proceso.
  `work_inbox.rs` coordina las fuentes; `work_inbox/detail.rs` las cargas y acciones
  por URL; `work_inbox/layout` la lista, menús y detalle nativos. Las respuestas se
  validan por fuente, generación y revisión de la tarea. Cambiar de conexión
  invalida el detalle. Los borradores permanecen con su URL y una confirmación de
  merge captura el head aprobado (`expectedHeadOid`). `src/ui/markdown.rs` renderiza
  CommonMark sin ejecutar HTML remoto. La actividad local se muestra en
  `activity.rs`. Solo se muestrea cuando esa sección y la ventana están activas.
  El contador sigue cada transcripción por posición y descarta los registros
  de más de 16 MiB hasta encontrar el siguiente salto de línea.
  `work_inbox/feed.rs` consulta GitHub al mostrar Repository o Changes. El
  adaptador descubre primero los remotos compatibles. Si no hay ninguno,
  evita consultar la cuenta de GitHub. Véase [Repository](repository.md).
  `work_inbox/local.rs` relaciona cada PR con la rama local de su proyecto
  (`GitPort::repository_refs`, refrescado en segundo plano con TTL) y ejecuta
  checkout, worktrees, push/pull y limpieza tras el merge como un único trabajo
  local a la vez, con el resultado junto al control que lo inició. Los worktrees
  de PR viven en `~/.vibra/worktrees`. La sección se llama Repository en la
  interfaz; sus pestañas (`RepositoryTab`) son History, Pull requests e Issues, y
  cada PR muestra su `PullStep`, lo que espera. `work_inbox/history.rs` lee el
  grafo de todas las ramas (`GitPort::branch_graph`) o solo de la actual, enlaza
  cada commit con su PR (el head de una rama con PR abierto, o el `(#N)` de un
  squash y el `Merge pull request #N` de un merge) y abre el commit en un
  `DiffView` incrustado (`set_embedded`, `show_commit`). Mientras History está
  en pantalla, la lista conserva su tarea seleccionada. Menús, el envío de la review de GitHub y las confirmaciones de PR son
  popovers anclados al control; `dismiss_inbox_menu` los cierra igual con Escape,
  un clic fuera o al cambiar de tarea, salvo la acción o review en curso.
  `work_inbox/review.rs` crea los tres
  visores de un PR (todo, desde la última review y por commit) y les entrega las
  marcas Viewed de GitHub (optimistas hasta la respuesta) y los hilos publicados.
  Cada archivo admite una escritura Viewed en curso y conserva el último
  valor solicitado. Las revisiones comparten los parches inmutables del PR.
  Los borradores y envíos pendientes sobreviven al filtrado y a la actualización
  de la lista durante la sesión.
  La review de GitHub fija el head leído (`commitOID`) y solo envía en línea los
  comentarios que caen en el patch del PR; el resto se cita en el cuerpo.
- `src/ports`: contratos de terminal, Git y filesystem; `src/infrastructure` implementa
  esos contratos y los repositorios de JSON.
- `src/infrastructure/paths.rs`: lecturas de archivos con límite, escrituras atómicas
  y control de revisiones. Workspace, settings, caché del Inbox y temas
  comparten el mismo lector; comprueba también el tamaño después de leer.
  La importación del preview toma el mismo lock que los guardados y comprueba
  dentro del lock que el destino siga ausente.
  Un documento ausente permite el primer arranque; un symlink roto bloquea carga
  y guardado. RevisionGuard protege revisión, recuperación y merge-input juntos.
  Workspace comparte una lectura/decode para migración y backups bajo lock.
- `src/infrastructure/process.rs`: captura acotada de comandos breves, entrada y
  salida concurrentes y cierre del grupo de procesos antes de reunir los lectores.
  Inbox, consulta de cuotas, lectura del llavero por CLI y generación de mensajes
  de commit usan este adaptador. Cada consumidor conserva su plazo y sus límites.
  El cierre de la salida estándar despierta al ejecutor, que verifica si el
  proceso terminó. Las consultas Git usan 30 segundos para lecturas y
  corte al byte adicional de truncamiento. Las escrituras conservan 120 segundos.
  La cancelación incluye los workers de entrada/salida aunque un descendiente
  mantenga una tubería abierta fuera del grupo.
- `src/infrastructure/login_shell.rs`: carga el entorno de login y delega los
  scripts propios a POSIX sh. GitHub y mensajes de commit comparten esa ruta;
  los prompts lanzados dentro de una terminal conservan su PATH ya establecido.
- `src/infrastructure/git/parsing.rs`: parsers puros de status, numstat, historial
  y patches. El estado porcelain v2 entrega la rama y la identidad del índice
  en una consulta. Solo se pide `numstat` para las partes con cambios.
  El adaptador Git mantiene la ejecución de comandos y las cachés.
  `catalog.rs` lista ramas locales (con tracking) y worktrees, y ejecuta las
  acciones locales de los PR; rechaza nombres que parezcan opciones y pasa `--`
  antes de ramas y rutas.
- `src/ui/workspace_view/mod.rs` coordina la ventana. `bootstrap.rs` recibe
  los ajustes leídos por `main`, incluido un posible error, y restaura la sesión.
  `storage.rs` gestiona la cola y el guardado al liberar la vista. Los hooks
  de agentes se comprueban en segundo plano.
- `status_bar.rs` programa el sondeo del proyecto activo cada cuatro segundos.
  `DiffView` comparte el estado del árbol de trabajo con la barra y el explorador.
  El índice de directorios se construye una vez por estado, al mostrar Files.
  Para las tarjetas de agentes de otros proyectos solo se solicita la rama.
  Changes actualiza su grafo cuando el panel lo necesita.
- `chat.rs` coordina envíos y cancelaciones. El historial usa la lista de
  altura variable de GPUI. Cada turno conserva su identidad al recortar el
  inicio de la conversación. Las respuestas ocultas siguen acumulando datos
  y se guardan al terminar sin invalidar la ventana por cada fragmento.
- Cada panel de chat o terminal puede tener una `ArtifactSession`. El chat nativo y la
  terminal comparten el lienzo de `src/ui/visualization`. `WorkspaceView`
  procesa las entregas pendientes incluso si el panel de origen está oculto.
  Al terminar el fotograma, crea una pestaña junto a la del agente y la
  selecciona solo si el agente sigue activo y el espacio de trabajo está
  disponible. Las siguientes entregas reutilizan el lienzo. `artifact_owner`
  vincula el panel del árbol de divisiones con el agente. El panel usa el
  arrastre, el zoom y la navegación habituales sin iniciar un PTY. El guardado
  excluye estos paneles temporales y conserva las ramas de terminales y chats.
  Solo una acción explícita crea una ventana independiente. Tanto esta
  ventana como el panel usan referencias débiles al mismo lienzo. WebKit
  conserva la versión interactiva abierta al cambiar de pestaña y oculta su
  superficie cuando queda fuera de la vista. El historial en memoria guarda
  hasta 12 versiones y 6 MiB de HTML. La vista de código y la exportación
  usan la versión seleccionada. El historial es independiente del modo de
  lectura y se adapta al ancho del panel. El menú de acciones usa AppKit
  para poder superponerse a WebKit. Se abre al terminar el evento de GPUI
  y devuelve el índice elegido entre comandos definidos por la aplicación.
  Mientras el lienzo está visible, `visualize/watch.rs` observa la carpeta
  inmediata del archivo del hilo. Filtra los eventos por ruta exacta y vuelve
  a validar el archivo en cada lectura, incluso tras un reemplazo atómico.
  Cada nombre identifica un marco y sus versiones. `artifacts/board.rs`
  conserva la cámara, la posición de los marcos y la selección al cambiar
  de vista. La cola de lectura conserva los marcos de una misma respuesta.
  Una revisión fijada y la más reciente del mismo marco se mantienen al
  recortar el historial. Las referencias que el usuario añade con el selector
  de imágenes se procesan en segundo plano y no cambian la ruta observada.
- `chat/host.rs` explica a los tres agentes cuándo conviene una visualización
  y cómo entregarla en cada turno. `domain/chat/visualize.rs` distingue
  fragmentos en línea, marcos con nombre y gráficos declarativos. El parser
  solo activa bloques explícitos de primer nivel en respuestas completas.
  Las referencias a archivos del hilo siguen restringidas a Codex.
- `automation/visuals.rs` ofrece publicación por entrada estándar y dos
  herramientas MCP por stdio. Ambos usan el socket existente y la credencial
  del panel de origen. El receptor comprueba la credencial, el tamaño y el
  contenido. Una publicación no incluye rutas, acciones ni acceso a otros
  paneles. Los hooks de Codex y Claude aportan contexto y pueden entregar
  bloques explícitos del último mensaje del agente principal. La skill
  portátil es opcional y se instala fuera de los proyectos.
- El documento principal de WebKit pertenece a Vibra. `board.js` recibe
  únicamente dimensiones de marcos aislados, sin red y sin interacción
  directa. Preview usa un reproductor independiente. `frame.js` guarda
  hasta 16 KiB de estado local por visualización. GPUI prepara una revisión
  con `modelContent` y las opciones visibles. `privateContent` queda fuera.
  Solo una acción explícita copia el texto o lo añade a un borrador. Un
  borrador para otro agente empieza en modo de lectura, sin compartir el hilo.
- `navigation.rs`, `projects.rs` y `tabs.rs`: secciones globales, proyectos y navegación
  entre terminales y revisión. `prepare_terminal_tab` aplica la transición compartida;
  `show_terminal_tab` añade el guardado y el foco inmediato. Los atajos y sus etiquetas
  cuentan la revisión dentro de la misma fila de tabs.
- `terminals.rs`: ciclo de vida de los PTY, visibilidad, foco, nombres de panes y
  entrega de eventos. El foco diferido comprueba que su pane siga seleccionado y visible.
  Un fallo nativo o mutex poisoned invalida el motor Ghostty; el snapshot Rust sigue
  disponible y el proceso se recolecta. TerminalView conserva `Failed` tras `Exit`
  y cancela entrada, búsquedas y pegados pendientes.
  Al restaurar, las terminales ocultas esperan a hacerse visibles para iniciar
  su shell. Las sesiones ya iniciadas siguen ejecutándose en segundo plano.
  En macOS, una PTY inactiva espera eventos de entrada, control o salida del
  hijo mediante `poll` y `kqueue`. Si el registro falla, conserva un tiempo
  de espera para detectar la salida. El cierre siempre tiene un plazo.
- `spaces.rs` actualiza la carpeta de cada proyecto según la terminal
  seleccionada (`follow_selected_space`). ⌘N abre un espacio con una terminal en el
  directorio personal. El módulo también construye la lista Agents,
  con una tarjeta por agente (estado y tiempo en él, tarea, space y rama),
  ordenada por urgencia (Needs you, Working, Idle) y con una altura que se
  arrastra (`agents_panel_height` en settings). La UI dice "space"; el
  código conserva `project`. Vigilar el home ignora `Library` y carpetas ocultas.
- `explorer.rs`: carga y selección de archivos, filas del árbol y creación de entradas.
  `files.rs` reúne las filas visibles, el watcher y los iconos/estados de Git.
  Los eventos de archivos conservan sus rutas para recargar solo la vista
  previa afectada. Si se pierden eventos se vuelve a comprobar todo el lote.
  Quick Open pide `FileSystemPort::search_files`; el adaptador local aplica ignores,
  recorre submódulos y conserva el presupuesto compartido de archivos. La captura
  de `git ls-files` pertenece al adaptador Git y comparte su lector acotado.
- `context_menu.rs`: menús de proyectos/panes y los prompts de nombres.
- `storage.rs`: debounce y errores de guardado de la vista.
  `src/infrastructure/persistence/queue.rs`: cola de escrituras fuera del hilo GPUI.
  Conserva un último estado por documento y comparte guardado y errores con la
  ruta de emergencia. El orden sigue siendo workspace y settings.
- `src/ui/diff_view/changes_panel.rs` dibuja Changes y su grafo.
  `work_inbox/local.rs` coordina las operaciones locales de Repository
  mediante `run_local_job` y refresca los visores al terminar.
- `src/ui/diff_view/repository.rs`: generaciones, cargas asíncronas y caché de
  documentos. `rows.rs`: lista virtualizada, scroll, pliegues y tarjetas de
  comentarios. `rendering.rs`: controles y estados vacíos. `history.rs`: tabla y
  grafo de commits. Todos operan sobre el mismo `DiffView`; las revisiones remotas
  continúan compartiendo los documentos y las filas de las revisiones locales.
  Por encima de 20.000 líneas por versión, el visor prepara solo el parche.
  Si este supera el límite de 50.000 filas se muestra un aviso. La caché
  descarta documentos cerrados cuando el total supera 100.000 filas o 16
  documentos. Los documentos abiertos se conservan.

## Contratos que conviene conservar

La interfaz muestra una fila de tabs por proyecto. Las aperturas interactivas y los
lanzamientos desde Review usan `open_tab_in_project`. El contenedor serializado
`TerminalWorkspaceSnapshot` se conserva para leer instalaciones anteriores; al
cargar la ventana, sus sesiones antiguas se consolidan sin perder tabs ni panes.
Los campos Swift y los grupos antiguos solo sirven para migrar datos. No deben
volver a usarse para construir la sidebar.
Los constructores de varias sesiones y sus operaciones antiguas están aislados en
`legacy_fixtures.rs`, compilado solo en tests. Ni el primer arranque puede crear
contenedores ocultos: también usa `open_tab_in_project`.

La selección de un pane desactiva el zoom de otro pane; el teclado nunca debe apuntar
a una terminal oculta. Los nombres manuales y de lanzamientos pertenecen al pane,
no al proceso del agente. Solo se descartan al cerrar ese pane. Cambiar su `cwd` no
renombra los contenedores antiguos. Los recorridos de sesiones devuelven referencias,
sin clonar el workspace en cada render de la barra de estado o el Inbox.
Las ediciones del tab seleccionado resuelven su selección y normalizan el proyecto
en un solo lugar. Insertar un terminal o un layout completo usa la misma operación
del árbol, para conservar geometría y orden.
Redimensionar por teclado afecta al divisor más cercano del eje pedido, incluso
cuando ya alcanzó su límite; ese caso no debe modificar un divisor ancestro.

`AppSettings` es la fuente de visibilidad de ambos sidebars. La vista conserva solo
el progreso de la animación. Settings comparte componentes para tarjetas y etiquetas;
los temas propios usan los mismos valores por defecto de roles que el resto del
catálogo, con sus colores particulares explícitos.
El catálogo propio está en `theme/user.rs`: sus IDs independientes de colisiones
se resuelven junto a aliases legacy antes de persistir una preferencia disponible.

La raíz del proyecto define Explorer, Changes y las terminales nuevas. Esa raíz
es la del space: el repositorio que contiene el `cwd` de su terminal
seleccionada, o esa carpeta si no hay repositorio (`FileSystemPort::space_root`
nunca sube hasta el home). `follow_selected_space` la actualiza cuando cambia el `cwd`
o la terminal seleccionada; las terminales existentes conservan su `cwd`. El
nombre sigue a la carpeta (`name_source` Automatic, `~` para el home) hasta que
el usuario lo renombra; un nombre vacío lo devuelve a la carpeta. Los workspaces
guardados antes no tienen `name_source` y lo resuelven al primer seguimiento:
un nombre distinto del de su carpeta se considera elegido.

Cerrar la última terminal conserva el espacio, su nombre y su carpeta. El
espacio permanece disponible para abrir otra sesión hasta que el usuario lo
cierre explícitamente. El antiguo Scratch (`"scratch": true` en el JSON)
se lee como un espacio más.

Los resultados asíncronos pertenecen al contexto que los pidió. La barra de estado,
Files y Changes leen el mismo estado Git de la carpeta activa. Changes usa una
generación al cambiar de proyecto para descartar resultados tardíos.
Los eventos de archivos recibidos mientras Git está ocupado se agrupan en una
actualización adicional.
Explorer limpia inmediatamente las filas del proyecto anterior al cambiar de raíz;
su generación descarta respuestas atrasadas. Cualquier cierre de la paleta cancela
su búsqueda pendiente. Cada envío de comentarios tiene un UUID propio: una respuesta
tardía no puede confirmar ni desbloquear otra revisión, incluso si reintenta los
mismos comentarios.

Al cerrar, la cola recibe el último estado de ambos documentos y espera a que
llegue al disco. No lanzar guardados independientes ni competir con la cola
durante el cierre. Los errores de carga y de guardado están separados; un guardado
no puede borrar el bloqueo de un JSON que no se pudo cargar.

Crear archivos pertenece a `FileSystemPort`, no a la UI. El adaptador local valida
la raíz y los padres existentes, incluidos enlaces simbólicos, antes de crear
rutas anidadas, y no reemplaza archivos existentes.

## Validación

`./Scripts/verify.sh` ejecuta formato, pruebas Rust, Clippy, pruebas de release y
validación de plist/scripts, además del harness nativo del parche `block`.
Las pruebas GPUI comprueban estado, eventos y destinos
de escritura. La revisión visual del diseño se realiza manualmente.
