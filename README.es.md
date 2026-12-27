[English](README.md) · **Español**

<h1 align="center">wow335-font-fov</h1>
<p align="center">Texto vectorial nítido, una cámara más abierta y unidades con contorno para WoW 3.3.5a, en un solo <code>d3d9.dll</code>. Experimental.</p>
<p align="center">
  <a href="#instalación">instalación</a> ·
  <a href="#campo-de-visión-de-la-cámara">campo de visión</a> ·
  <a href="#contorno-de-unidades">contorno de unidades</a> ·
  <a href="#me-van-a-banear">baneos</a> ·
  <a href="#qué-falla">qué falla</a> ·
  <a href="docs/internals.md">por dentro</a> ·
  <a href="docs/design.md">diseño</a>
</p>
<p align="center">
  <a href="https://github.com/zxxdev/wow335-font-fov/releases/latest"><img alt="release" src="https://img.shields.io/github/v/release/zxxdev/wow335-font-fov?style=for-the-badge&labelColor=313244&color=a6e3a1"></a>
  <a href="https://github.com/zxxdev/wow335-font-fov/actions/workflows/ci.yml?query=branch%3Amain"><img alt="ci" src="https://img.shields.io/github/actions/workflow/status/zxxdev/wow335-font-fov/ci.yml?branch=main&style=for-the-badge&labelColor=313244&label=ci"></a>
  <img alt="client 3.3.5a (12340)" src="https://img.shields.io/badge/client-3.3.5a%20(12340)-fab387?style=for-the-badge&labelColor=313244">
  <img alt="status experimental" src="https://img.shields.io/badge/status-experimental-f38ba8?style=for-the-badge&labelColor=313244">
  <img alt="license GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-b4befe?style=for-the-badge&labelColor=313244">
</p>

> **Basado en [wow-font-d3d9](https://github.com/mightsleep/wow-font-d3d9),
> de mightsleep**, cuyo historial este repositorio conserva sin cambios.
> Añade dos cosas, las dos configurables en el mismo ini y apagadas si no
> se piden: el campo de visión de la cámara
> ([más abajo](#campo-de-visión-de-la-cámara)) y un contorno alrededor de
> las unidades, como el *Outline Mode* de retail
> ([más abajo](#contorno-de-unidades)). Todo lo relativo al texto es
> trabajo de mightsleep; donde este README habla en primera persona, lo
> está citando.

Un `d3d9.dll` intermediario (proxy) para el cliente de World of Warcraft
3.3.5a (versión 12340). El cliente dibuja cada glifo una sola vez en un
mapa de bits pequeño y pinta el texto a partir de él, así que el texto
que la interfaz o un addon agrandan se ve borroso. El proxy guarda el
contorno de cada glifo en texturas propias y cambia el sombreador de
píxeles por uno que calcula qué parte de cada píxel cubre ese contorno.
Los bordes y las esquinas se mantienen nítidos a cualquier escala. El
cliente sigue eligiendo las fuentes, tamaños, colores y disposición; solo
cambia cómo se rellenan las letras.

<p align="center">
  <img alt="Tres líneas de texto, cada una como la dibuja el cliente y como la dibuja el proxy" src="docs/compare.png" width="896">
</p>

Los glifos de 32 px del cliente estirados entre dos y tres veces y media
su tamaño, como un nombre de placa grande o un texto de WeakAuras, y el
mismo fotograma con el proxy activado. Píxeles de pantalla, sin ampliar.
El texto dibujado a 1:1 se ve igual en los dos casos.

Así que esto es un rasterizador de fuentes que vive dentro de un
sombreador de píxeles de Direct3D 9, en un cliente de 2010, escrito por
una sola persona. Es una primera versión y se comporta como tal. Aun así,
juego con él a diario.

## Dónde se ha probado

- Un AzerothCore local en un contenedor de podman, y Warmane, donde juego
  con él a diario: Linux, Wine 11.19, DXVK 3.1.1, un portátil con RTX 5060.
- Windows 10 con una AMD RX 480 (controlador 31.0.21921.1000). Una sola
  tarjeta es toda la matriz de pruebas en Windows. La CI añade Windows
  Server 2022 y 2025 sin GPU, donde la DLL tiene que cargar y Direct3D
  tiene que aceptar el sombreador; allí nadie mira un píxel.
- El contorno de unidades, en una sola máquina: Windows 11, una RTX 3070,
  DXVK 3.2.0 cargado por debajo del proxy como `d3d9_real.dll`.
- En ningún otro sitio. La compilación con MSVC no está probada, y
  cualquier versión del cliente distinta de la 12340 no está soportada: el
  proxy lee las estructuras del cliente en posiciones fijas.

## ¿Me van a banear?

Juego con él en Warmane a diario y no me han baneado (todavía), que es una
muestra de uno. No veo motivo para que pase:

- No modifica código, ni en Wow.exe, ni en el `d3d9.dll` real ni en ningún
  sitio, salvo que configures `portrait_size` (ver
  [más abajo](#retratos-de-unidades)). Reenvía todas las llamadas y
  engancha los objetos de Direct3D haciéndolos apuntar a una copia
  modificada de su vtable. No se engancha nada fuera de Direct3D 9, salvo
  que pidas el arreglo del cursor de más abajo, que pone un procedimiento
  de ventana delante del del cliente.
- Lee las tablas de fuentes del cliente con `ReadProcessMemory` sobre su
  propio proceso y no escribe en la memoria del cliente más que esos
  punteros de vtable y, solo mientras `fov` en el ini no sea 0, un número
  decimal: el campo de visión de la cámara (ver
  [más abajo](#campo-de-visión-de-la-cámara)).
- No abre conexiones de red, y solo escribe ficheros junto a Wow.exe (un
  registro y una caché, ver más abajo) y en su carpeta `Logs` (el
  registro, cuando esa carpeta existe).

El contorno de unidades va más allá, y solo si `unit_outline` no es 0 al
arrancar el juego (con 0 ni siquiera se engancha): recorre la lista de
objetos del cliente, lee tu registro de misiones y llama a cuatro
funciones del propio cliente desde el hilo del juego (ver
[más abajo](#contorno-de-unidades)). Sigue sin modificar código, no
escribe nada en la memoria del cliente y no dibuja nada a través de las
paredes (salvo que al controlador gráfico le falte el formato INTZ, ver
más abajo); pero leer y llamar al cliente así es también lo que hacen los
bots, de modo que, si te preocupa el sistema antitrampas de tu servidor,
déjalo en 0.

Lo que no puede ocultar es que es una DLL en la carpeta del juego, así que
aparece en la lista de módulos del proceso. Los servidores privados usan
antitrampas (Warden) que puede mirar esa lista, y que a un servidor le
moleste o no un renderizador de fuentes lo decide el servidor. Tu cuenta,
tu riesgo. `WOW_FONT_D3D9=0` hace que reenvíe las llamadas y no haga nada
más.

## Instalación

1. Descarga `d3d9.dll` de la
   [última versión publicada](https://github.com/zxxdev/wow335-font-fov/releases/latest).
2. Cópialo junto a `Wow.exe`.
3. Arranca el juego. Un `wow-font-d3d9.log` indica que el proxy ha
   cargado. Va en la carpeta `Logs` junto a `Wow.exe`, donde el cliente
   guarda sus propios registros, o junto a `Wow.exe` si esa carpeta no
   existe (no se crea); si una versión anterior dejó uno junto a
   `Wow.exe`, se mueve a `Logs` la primera vez. Cada ejecución añade al
   final; al pasar de 2 MiB empieza de nuevo y el anterior se guarda como
   `wow-font-d3d9.log.old`.

El proxy carga el `d3d9.dll` real desde el directorio del sistema. Si ya
tienes un `d3d9.dll` en la carpeta del juego (DXVK, ReShade), renómbralo a
`d3d9_real.dll` antes de copiar el proxy: el fichero con ese nombre junto
a `Wow.exe` es el que carga el proxy, se arranque el juego como se
arranque. `WOW_FONT_D3D9_REAL` indica otro fichero, si lo necesitas.

El registro dice cuál ha cogido y si es DXVK. Si el fichero resulta ser el
propio proxy (renombraste el que no era), se deja en paz y se usa el del
sistema.

En Wine, indícale que coja la DLL de la carpeta del juego:

    WINEDLLOVERRIDES="d3d9=n,b" wine Wow.exe

(en Lutris: opciones del ejecutor, sustituciones de DLL, `d3d9` = `n,b`).
El `d3d9.dll` real es entonces el del prefijo: wined3d, o DXVK si está
instalado allí.

Para quitarlo, borra `d3d9.dll`. Los demás ficheros del proxy,
`wow-font-d3d9.log`, `wow-font-d3d9.ini` y `Cache\wow-font-d3d9\`, también
se pueden borrar.

## Ajustes

`wow-font-d3d9.ini` junto a `Wow.exe`, una línea `clave = número` por
ajuste, con `#` para los comentarios. Se vuelve a leer cada vez que
cambia, con el juego en marcha, así que poner `v2 = 0` y volver compara en
el sitio el texto del proxy con el del cliente.

| clave     | por defecto | significado |
|-----------|---------|---------|
| `gamma`   | 1.5     | alfa = cobertura^(1/gamma) para texto blanco, 1 - (1 - cobertura)^(1/gamma) para negro (sombras, bordes), y entre medias según la luminosidad del color |
| `outline` | 0.25    | píxeles que se suman al radio de borde del cliente |
| `v2`      | 1       | 0: los mapas de bits del cliente para todas las fuentes, como sin el proxy |
| `words`   | 1       | 0: el texto ampliado lee las bandas, no las palabras por téxel; 2: el camino de las palabras, coloreado |
| `fov`     | 0       | campo de visión de la cámara en grados, de 20 a 175; 0 deja el del cliente ([más abajo](#campo-de-visión-de-la-cámara)) |
| `unit_outline` | 0  | 0 apagado; 1 objetivos de misión; 2 esos y la unidad bajo el ratón; 3 esos y también el objetivo seleccionado ([más abajo](#contorno-de-unidades)). Se lee al arrancar el juego: pasar de 0 a encendido exige reiniciar |
| `portrait_size` | 0 | lado en téxeles de los retratos de unidad: 128, 256 o 512 en lugar de los 64 del cliente; cambia cuatro o cinco puntos del código del cliente ([más abajo](#retratos-de-unidades)). Se lee al arrancar el juego: un cambio exige reiniciar |

Variables de entorno:

| variable               | significado |
|------------------------|---------|
| `WOW_FONT_D3D9`        | `0`: solo reenviar |
| `WOW_FONT_D3D9_REAL`   | ruta del `d3d9.dll` real, en lugar de `d3d9_real.dll` o el del sistema |
| `WOW_FONT_D3D9_FONTS`  | una carpeta más donde buscar ficheros de fuentes |
| `WOW_FONT_D3D9_TRACE`  | `1`: tiempos de CPU y GPU al registro cada 5 s |
| `WOW_FONT_D3D9_CURSOR` | `1`: en Wine, evita que el cursor por hardware parpadee al mover el ratón |

## Campo de visión de la cámara

`fov = 110` en `wow-font-d3d9.ini` abre la cámara a 110 grados; vale
cualquier valor de 20 a 175, y la cámara sigue el cambio al momento, con
el juego en marcha. `fov = 0`, o no poner la línea, devuelve el del
cliente y a partir de ahí no toca la cámara.

Qué hace en cada fotograma: lee la dirección de la cámara como lo hace la
propia función `GetActiveCamera` del cliente (el puntero del marco del
mundo en `0xb7436c`, su cámara en `+0x7e20`) y, si el campo de visión de
la cámara (`+0x40`, en radianes) no es el pedido, lo escribe. Una cámara
que el cliente crea de nuevo, tras una pantalla de carga, lo recibe otra
vez. Antes de todo eso compara el código de `GetActiveCamera` con el de la
versión 12340: en cualquier otro cliente el ajuste no hace nada y el
registro lo dice. Cada vez que el valor se escribe por primera vez en una
cámara, y cuando se devuelve el del cliente, el registro indica cuál era
el valor del cliente.

A diferencia del texto, esto escribe en la memoria del cliente. Otras
herramientas escriben el mismo valor; aun así, si al antitrampas de tu
servidor le molestan las escrituras en memoria, deja `fov = 0`. No lo
configures aquí y en otra herramienta (Transmorpher, TweakWoW2) a la vez:
cada una volvería a poner su valor encima del de la otra.

## Retratos de unidades

`portrait_size = 128` en `wow-font-d3d9.ini` hace que el cliente dibuje los
retratos de unidad (lo que dibuja `SetPortraitTexture` para los addons,
entre otros) a 128x128 en lugar de 64x64, como los parches de Wow.exe
conocidos como «HD128», sin un Wow.exe parcheado. `256` y `512` van más
allá, para retratos que se muestran grandes o en una pantalla 4K; cada
escalón cuesta cuatro veces la memoria del anterior por cada retrato que
el cliente guarda (512 es 1 MiB por retrato). Cualquier otro valor deja
los 64 del cliente. Se lee una vez, al arrancar el juego.

Hace en memoria lo que hacen esos parches: los dos puntos que guardan el
tamaño 64 reciben el nuevo, y las dos llamadas que lo pasan como argumento
atraviesan dos funciones pequeñas del proxy que pasan el tamaño nuevo y
saltan a la del cliente. El cliente redondea un retrato con una máscara
que solo tiene para 64 y 128; con 256 y 512 la llamada que pide la máscara
también pasa por el proxy, que redondea una vez la del cliente (cuadrada).
Antes de escribir nada compara los cinco puntos con el código de la
versión 12340; ante cualquier diferencia, otro cliente o un Wow.exe que ya
lleve un parche así, no escribe nada y el registro dice dónde.

Los iconos que un addon mete en un retrato (`SetPortraitToTexture`, como
iconos de debuff o de clase) se quedan en 64: el cliente los crea por un
camino aparte, a partir de ficheros de icono que de todos modos son de
64x64.

Este es el único ajuste que cambia el código del cliente, y el código es
lo que mira un antitrampas. Si el de tu servidor te preocupa, deja
`portrait_size = 0`: así no se lee ni se escribe nada de esto. No lo uses
con un Wow.exe parcheado para retratos HD: el proxy no lo toca, de modo
que ahí el ajuste no hace nada.

## Contorno de unidades

Un resplandor fino alrededor de las unidades, como el que dibuja el
*Outline Mode* de retail desde Warlords of Draenor. `unit_outline` en
`wow-font-d3d9.ini` elige qué lo lleva, con las opciones de retail:

| valor | con contorno |
|-------|----------|
| 0     | nada; los enganches del contorno ni se instalan (por defecto) |
| 1     | objetivos de misión: criaturas vivas que una misión de tu registro aún pide, en amarillo |
| 2     | esas, y la unidad bajo el ratón (el valor por defecto de retail) |
| 3     | esas, la unidad bajo el ratón y tu objetivo |

<p align="center">
  <img alt="Captura dentro del juego de WoW 3.3.5a: dos Kobold Vermin, los dos objetivos de misión, cada uno con un contorno amarillo fino alrededor de su modelo." src="docs/outline.png" width="560">
</p>

Dos criaturas que una misión aún pide, con contorno amarillo, mientras se
escribía esta función. Recorte 1:1, sin escalar; el arco blanco es de otro
addon.

La unidad bajo el ratón y el objetivo toman el color que les da el propio
marco de objetivo del cliente (rojo, amarillo, verde, azul para un jugador
amistoso sin JcJ activado, gris cuando otro ya la ha marcado). Empiezan
brillantes y se asientan en 0,9 s (ratón) o 0,32 s (objetivo), los tiempos
de desvanecimiento de los ajustes de retail; un objetivo de misión bajo el
ratón sigue amarillo. De los objetivos de misión se marcan los 16 más
cercanos a menos de 80 yardas. Las paredes, los árboles y cualquier cosa
delante de la unidad tapan su contorno (con el formato de profundidad
INTZ, que tienen los controladores actuales y DXVK; ver
[qué falla](#qué-falla)).

Cuando no hay nada que marcar (ninguna misión en el registro, ninguna de
sus criaturas cerca, nada bajo el ratón) cuesta la lectura de una marca
por dibujado, así que se puede dejar encendido en un personaje que nunca
hace misiones. Entre 1, 2 y 3 el ini se puede cambiar con el juego en
marcha; a 0 y de vuelta, también, si estaba encendido al arrancar. Si era
0 al arrancar el juego, el registro pide reiniciar.

Cómo lo hace:

1. **Qué marcar**, cuatro veces por segundo y al momento cuando cambian el
   ratón o el objetivo. Recorre la lista de objetos del cliente, lee qué
   misiones tienes abiertas y pregunta a la función del cliente que hay
   detrás de las líneas de misión de sus descripciones emergentes
   (`0x5e2370`) si una misión pide una criatura, una vez por tipo hasta que
   cambie el registro. Los colores salen de la función que hay detrás del
   marco de objetivo (`0x521bf0`). El GUID del jugador (`0x4d3790`) y un
   objeto a partir de un GUID (`0x4d4db0`) son las otras dos funciones que
   se llaman.
2. **Qué dibujados son de una unidad.** En cada dibujado indexado busca en
   la pila de su propio hilo el marco de la función del cliente que dibuja
   los lotes de modelos (`0x8203b0`, llamada desde un solo sitio), que
   guarda el modelo que se está dibujando. Las armas y monturas se
   encuentran por su modelo padre.
3. **Sello.** Ese dibujado se repite en una máscara propia del proxy, al
   doble del tamaño de la pantalla, con su profundidad guardada al lado.
4. **Composición**, una vez por fotograma, justo antes de dibujar la
   interfaz: la máscara se reduce al tamaño de la pantalla, se extiende en
   un resplandor fino por fuera de la silueta y se dibuja sobre la escena
   comparándola con el búfer de profundidad del cliente, de modo que lo que
   está delante de la unidad lo tapa. Para entonces todo está en el búfer
   de profundidad; cuando se dibujó la unidad, muchas veces aún no lo
   estaba.

Antes de todo ello se compara el código del que depende con el de la
versión 12340; en cualquier otro cliente el ajuste no hace nada y el
registro lo dice. Por qué se hace así y no parcheando el cliente:
[ADR 2](docs/adr/0002-unit-outline.md).

## Qué falla

Conocido y sin arreglar:

- Cuesta tiempo de GPU: medio milisegundo por fotograma de mediana en mis
  sesiones, de 0,2 a 1,3 ms la mayor parte del tiempo (GPU RTX 5060 de
  portátil con DXVK), más o menos un octavo del fotograma. El texto con
  sombra paga dos veces, porque el cliente dibuja la sombra como las mismas
  letras otra vez en negro.
- La primera vez que aparece una fuente a un tamaño, sus celdas se calculan
  en el hilo del juego: se han visto tirones de hasta unos 20 ms, una vez.
  Después salen de una caché en disco, hasta que una actualización de la
  DLL cambie el codificador y la caché empiece de nuevo.
- El alfa de un borde es una rampa sobre la distancia al glifo, que es el
  área real solo para un borde recto más ancho que un píxel. El texto con
  borde dibujado a la mitad de tamaño tiene aproximadamente un píxel de
  cada siete desviado más de 16/255. A tamaño completo y por encima es
  menos del 1,2 %.
- El texto negro dibujado exactamente a 1:1 recupera su cobertura de un
  byte pensado para texto blanco, y pierde hasta 16/255 en algunos píxeles
  del borde.
- Las fuentes monocromas (de píxel), el texto dibujado sin un sombreador de
  vértices vs_3_0 y las fuentes cuyo fichero el proxy no encuentra se
  quedan con los mapas de bits del cliente.
- En el Direct3D 9 propio de Windows el decodificador (unas 1450
  instrucciones ps_3_0) solo ha corrido en esa tarjeta AMD. Si un
  dispositivo lo rechaza, el registro dice por qué (líneas que empiezan por
  `diag:`) y lo compila el `d3dcompiler_47` de Microsoft, unos 11 s al
  arrancar; si eso también se rechaza, el texto sigue siendo el del
  cliente.
- Otros mods que redibujan el texto del juego (Lexara, la HD Font de
  TweakWoW2, el modo MSDF de awesome_wotlk) actúan sobre los mismos
  dibujados. Usa uno solo; no se ha probado nada a la vez.
- Debajo de otro `d3d9.dll` que cargue este como su DLL real fallan dos
  cosas. El cliente libera `d3d9.dll` y lo vuelve a cargar por nombre, y si
  la DLL que hay debajo de esta también se llama `d3d9.dll` (la del sistema
  se llama así), el cliente coge esa y se salta las dos; un `d3d9_real.dll`
  junto a `Wow.exe` lo evita. Y el proxy reconoce una fuente por el puntero
  de textura que guarda el cliente: un envoltorio que le entregue al
  cliente sustitutos de sus texturas (Northlight lo hace) deja todas las
  fuentes sin reconocer y el texto como el del cliente. Lo probé una vez;
  lo primero está resuelto, lo segundo no.

El contorno de unidades, conocido y sin arreglar:

- Solo las criaturas que una misión pide matar son objetivos de misión: la
  función del cliente responde por esas. Los objetos del mundo en los que
  hay que hacer clic, y las criaturas que solo sueltan un objeto de misión,
  no tienen contorno.
- El contorno se dibuja 3 yardas más cerca que la unidad, para que el suelo
  y la hierba a sus pies no lo rompan en motas. Algo más fino que eso justo
  delante de la unidad no lo tapa.
- Sin el formato de profundidad INTZ (un formato de fabricante; lo tienen
  los controladores actuales y DXVK) se dibuja sin profundidad, a través de
  las paredes, y el registro lo dice una vez.
- Los 16 más cercanos se determinan con una posición en `+0x798` de cada
  unidad, que leen los bots de esta versión pero que no se ha visto leer al
  código del cliente; solo se usa cuando la del propio jugador se lee como
  un lugar del mundo, y sin ella los 16 no son los más cercanos.
- Cuesta tiempo de CPU en cada dibujado del mundo mientras hay algo marcado.
  El registro dice cuánto cada 30 s; no se ha medido con esta versión.

Es probable que haya más fallos desconocidos. Abre una
[incidencia](https://github.com/zxxdev/wow335-font-fov/issues) con
`wow-font-d3d9.log` (indica la GPU y su controlador, y Wine y DXVK donde
los haya), tu sistema operativo, una captura y los addons que dibujan el
texto en cuestión. Una captura con `v2 = 0` junto a otra con `v2 = 1`
muestra si el problema es del proxy.

## Cómo lo hace

1. **De quién son los glifos.** El cliente guarda en una lista todas las
   fuentes que crea. El proxy encuentra la lista en la memoria del cliente
   y, cada vez que el cliente sube una caché de glifos, lee a qué fuente
   pertenece y qué glifo hay en cada celda.
2. **Contornos.** Lee el propio fichero de la fuente (de la carpeta del
   juego o de los archivos MPQ del cliente), corta cada glifo en trozos
   cuadráticos monótonos sobre una rejilla de 16 bits, une los contornos
   que se solapan y guarda los trozos, uno por téxel, en una textura de
   coma flotante.
3. **Por téxel.** Junto a cada caché de glifos del cliente guarda un byte
   por téxel (la cobertura exacta a 1:1) y una palabra que nombra los pocos
   trozos que un píxel ampliado puede tocar ahí.
4. **Por píxel.** Mientras hay una caché de glifos enlazada, el dispositivo
   recibe el sombreador de píxeles del proxy en lugar del del cliente. El
   texto dibujado a 1:1 lee el byte. Todo lo demás integra el contorno sobre
   el cuadrado del píxel: teorema de Green, una sola fórmula de raíz sin
   casos, Gauss de dos puntos, que es exacta para las cúbicas que aparecen.
   Sin muestreo.
5. **Una vez.** Los bytes, las palabras y los contornos van a una caché en
   disco, así que a partir de la primera sesión solo se leen.

La versión larga, con los costes, la compilación y las pruebas, está en
[docs/internals.md](docs/internals.md). Los trucos, numerados, cada uno con
por qué se sostiene y qué aportó, están en
[docs/design.md](docs/design.md). Esos documentos y los ADR están en inglés.

## Compilación

    nix build            # result/d3d9.dll
    nix flake check      # compilación, linters, pruebas, bytecode de los sombreadores, imports y exports de la DLL

Las versiones publicadas se compilan desde una etiqueta y son
reproducibles: `nix build github:zxxdev/wow335-font-fov/vX.Y.Z#release` da
los mismos bytes que la descarga. Cómo compilar sin Nix, las pruebas y el
banco de medidas están en [docs/internals.md](docs/internals.md).

## Créditos

El renderizador de texto, su diseño y su documentación son
[wow-font-d3d9, de mightsleep](https://github.com/mightsleep/wow-font-d3d9).
Que el campo de visión de la cámara está en `GetActiveCamera()` + `0x40` es
como lo configura [Transmorpher](https://github.com/Kirazul/Transmorpher);
el código de aquí está escrito de nuevo y se ha comprobado con las
instrucciones del propio cliente 12340 (ver `src/camera.rs`).

El contorno de unidades sigue el *Outline Mode* de retail (sus modos,
colores y tiempos de desvanecimiento) y el enfoque de
[wxl-unit-outline](https://github.com/WarcraftXL-Extensions/wxl-unit-outline)
(GPL-3.0), de WarcraftXL: sellar en una máscara los lotes de los modelos
marcados y extenderla. Su código no se usa aquí; wxl-unit-outline desvía el
código del cliente, y esto encuentra el mismo modelo desde la pila.

La disposición de las estructuras del cliente sigue a
[whoa](https://github.com/whoahq/whoa) y
[squall](https://github.com/whoahq/squall), corregida donde un volcado del
cliente no coincidía. El lector de MPQ sigue las descripciones del formato
de StormLib y de Ladislav Zezula. Las fuentes las analiza
[ttf-parser](https://github.com/harfbuzz/ttf-parser), y los sectores MPQ los
descomprime [miniz_oxide](https://github.com/Frommi/miniz_oxide).

## Licencia

Copyright 2026 mightsleep; el campo de visión y el contorno de unidades,
copyright 2026 zxxdev.
GPL-3.0-or-later; ver `LICENSE`.
