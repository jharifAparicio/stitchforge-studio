# Especificación Técnica Maestro — Embroidery Studio Open Source (SRS v1.0)

## 1. Arquitectura de Datos, Unidades y Jerarquía de Archivos
- **Sistema de Unidades:** Precisión interna en milímetros y décimas de milímetro (`10 puntos = 1 mm`). Los parámetros de densidad y longitud de puntada operan siempre en `mm`.
- **Formato Nativo Paramétrico ("Grado A"):** Almacena el árbol completo de objetos vectoriales (contornos externos e internos/agujeros), nodos rectos/curvos con manejadores Bézier, puntos de Entrada/Salida (`Entry/Exit`), líneas de ángulo de puntada, objetos de texto paramétricos, objetos compuestos (`Apliqué`, `Ramificados`), múltiples combinaciones de color (`Colorways`), metadatos de producción y caché de puntadas. Permite escalar, rotar, inclinar y deformar regenerando puntadas con densidad exacta.
- **Archivos de Máquina ("Grado D" — `.DST`, `.EXP`):** Contienen únicamente coordenadas relativas/absolutas $(X, Y)$ y comandos de control (puntada normal, salto, recorte, cambio de color/parada, fin). Sin reconocimiento inverso, se tratan como bloques manuales delimitados por cortes/cambios de color (tolerancia de re-escalado $\pm 5\%–10\%$).
- **Jerarquía de Herencia de Propiedades (menor a mayor prioridad):**
  1. `Plantilla Base (NORMAL)`: Valores globales predeterminados.
  2. `Perfil de Tela (Auto Fabric)`: Sobrescribe densidad, refuerzo (`Underlay`) y compensación de tire según sustrato (tejido plano vs. tejido de punto/elástico).
  3. `Propiedades Actuales / Individuales`: Sobrescriben la tela para objetos específicos o nuevos trazos en la sesión.

## 2. Restricciones Físicas, Bastidores y Protocolos de Máquina
- **Puntada máxima:** `12.1 mm` (codificación ternaria Tajima `.DST`) / `12.7 mm` (binaria Barudan/Melco `.EXP`).
- **Puntada mínima:** `0.30 mm` – `0.40 mm` (filtro automático de puntadas pequeñas activo continuamente o al exportar para evitar nidos de hilo, flameado y rotura de aguja; preserva siempre funciones vacías explícitas).
- **Salto máximo (`Max Jump`):** `7.0 mm` – `12.7 mm` (medible por distancia radial o por proyección máxima en ejes $X, Y$).
- **Comandos de máquina:**
  - `Recorte (Trim)`: Código explícito o secuencia de saltos vacíos consecutivos (ej. `2` o `3` saltos) según perfil de máquina.
  - `Cambio de color`: Comando de `Parada` (1 aguja) o `Número de aguja` (multiaguja/multicabezal).
  - `Fin de diseño`: Código explícito de fin o parada, con retorno opcional del bastidor al origen $(0,0)$.
- **Encuadre, Bastidores (Aros) e Inicio/Fin Automáticos:**
  - Geometrías de aro: `Círculo` (diámetro), `Cuadrado` (ancho), `Rectángulo` (ancho $\times$ alto), `Óvalo` (ancho, alto recto, alto total) y `Rectángulo redondeado` (ancho, alto, radio de esquina).
  - `Aro Automático`: Selecciona el aro más pequeño de la lista activa del taller que contenga el bounding box del diseño; soporta centrado automático (geométrico o en inicio de aguja) o posicionamiento manual fijo.
  - `Inicio y Fin Automáticos`: Conecta la primera y última puntada del diseño hacia uno de 9 puntos de anclaje predefinidos (ej. `Centro-Centro` o `Inferior-Centro` para gorras) o `Regresar al inicio` mediante saltos/corridos (`7.0–12.7 mm`).

## 3. Motores de Generación de Puntada

### 3.1. Puntadas de Contorno (`Run`)
- **Corrido Simple (`Run`):** Longitud base `2.50 mm` (rango `1.80–4.00 mm`). Soporta **Longitud variable** en curvas cerradas respetando un `Espacio de cuerda (Chord Gap)` de `0.05–0.07 mm` y `Longitud mínima` de `0.80 mm`.
- **Corrido Triple (`Triple Run`):** Repite cada segmento `3` veces (adelante-atrás-adelante) con mismo control de cuerda.
- **Corrido Escultura (`Sculpture Run`):** Alterna tramos A y B con longitudes y repeticiones independientes (base: tramo A `2.50 mm` x `3` pasadas, tramo B `2.50 mm` x `1` pasada).
- **Refuerzo de contornos:** `Retroceder` (duplica contorno en sentido inverso para formas abiertas) y `Repetir` (duplica en mismo sentido para formas cerradas).

### 3.2. Columna Satén (`Plumetís`)
- **Tabla de Espaciado Automático (`Auto Spacing`):** Interpola el espaciado según el ancho local de la columna:
  - `0.10 mm` $\rightarrow$ `0.54 mm` | `0.50 mm` $\rightarrow$ `0.51 mm` | `1.00 mm` $\rightarrow$ `0.49 mm`
  - `1.50 mm` $\rightarrow$ `0.47 mm` | `2.00 mm` $\rightarrow$ `0.46 mm` | `3.00 mm` $\rightarrow$ `0.42 mm`
  - `4.00 mm` $\rightarrow$ `0.40 mm` | `5.00 mm` $\rightarrow$ `0.37 mm` | `6.00 mm` $\rightarrow$ `0.36 mm`
  - `7.00–8.00 mm` $\rightarrow$ `0.34 mm`
- **Ajustes de densidad y grosor de hilo:** Multiplicador porcentual (base `90%–100%`) más offset por denier: Denier 40 (`+0.01 mm`), Denier 30 (`+0.03 mm`), Denier 80 (`-0.03 mm`), Denier 100 (`-0.06 mm`).
- **División Automática (`Auto Split`):** Divide puntadas mayores a `7.00 mm` distribuyendo penetraciones intermedias de forma aleatoria (`Long. mín. 0.40 mm`). Alternativa: `Salto Automático` para conservar puntadas largas sin dividir.
- **Reducción de Amontonamiento en Curvas:**
  - `Espaciado Fraccional`: Calcula el espaciado en una fracción `0.00–1.00` entre borde exterior (`0.00`) e interior (`1.00`); valor óptimo `0.33`.
  - `Acortamiento de Puntada (Shortening)`: Cuando el espaciado interior cae por debajo de un umbral (ej. `< 40%–90%` del nominal), acorta hasta `5` puntadas consecutivas aplicando perfiles escalonados/dentados (ej. 1 puntada: `80%`; 2 puntadas: `85%, 70%`; 3 puntadas: `70%, 90%, 70%`) con aleatorización opcional.
- **Esquinas Inteligentes (`Smart Corners`):**
  - `Esquina en Mitra`: Divide la esquina en dos segmentos unidos en bisectriz para ángulos menores al umbral (base `< 45°`, traslape `0.5–1.5 mm`).
  - `Esquina en Gorra (Cap)`: Cubre esquinas muy agudas (`< 20°–30°`) con un bloque transversal; si excede la longitud máxima configurada, revierte automáticamente a `Mitra`.
  - `Esquina de Traslape (Tidori)`: Superpone ambos lados en esquinas `< 45°–110°` (modo completo o dividido con extensión de curva).
  - `Fracción de esquina` (`0.25–0.80`, base `0.50`) y redondeo opcional en columnas de ancho uniforme (`Columna C`).

### 3.3. Relleno Tatami
- **Parámetros base:** Espaciado entre filas `0.40 mm`, longitud de puntada `4.00 mm`, longitud mínima `0.40 mm`.
- **Desplazamientos (`Stagger`) y Partición:**
  - Fracciones de desplazamiento `A` y `B` (`0.25 / 0.25` para textura lisa; `0.00 / 0.00` para líneas horizontales; `0.50 / 0.25` o `0.30 / 0.60` para diagonales) + factor aleatorio (`0%–100%`).
  - `Línea de Partición`: Secuencias de hasta 8 nodos (`0–7`) con ángulo de cuadrícula configurable.
- **Pespunte (`Backstitch`):** `Estándar` (escalonado para alta densidad), `Línea de orla / Trapunto` (bordes limpios en rellenos abiertos) y `Diagonal` (formas curvas).
- **Sub-segmentos:** `Traslape (Overlap)` de `2` filas (rango `1–5`) con ángulo de huso de `22.5°` en uniones internas, y `Margen de desplazamiento` de `1.50 mm` para ocultar corridos internos lejos del borde.

### 3.4. Bordado Apliqué (`Appliqué`)
- **Arquitectura de 4 Capas Secuenciales:**
  1. `Corrido de guía`: Longitud `1.50 mm`, desplazamiento `0.00 mm`.
  2. `Línea de corte`: Generada en modo `Recortar en lugar` (omitida en `Pre-cortar`), seguida de parada y desplazamiento `Bastidor fuera (Frame Out)` configurable en $(X, Y)$ relativo al centro superior.
  3. `Puntada de hilván`: `Zigzag de orilla` (espaciado `5.00 mm`, repeticiones `2`, ancho `2.00 mm`), `Puntada E` o `Corrido`.
  4. `Puntada de cobertura`: `Satín` (ancho `2.40 mm`), `Zigzag`, `Puntada E` o `Satín con realce`.
- **Optimización Multi-Apliqué:** `Apliqué parcial` (suprime cobertura en zonas superpuestas) y `Combinar componentes apliqué` (reagrupa todos los corridos de guía primero, luego hilvanes y finalmente coberturas para evitar múltiples paradas).

## 4. Física de Compensación y Conectividad
- **Refuerzo (`Underlay`):** Soporta 1 o 2 capas aplicadas **por segmento** o **por forma completa** (en objetos ramificados/letras) con márgenes independientes (`M1`, `M2`, `M3`, admitiendo valores negativos en uniones):
  - *Corrido Centrado / de Borde:* Longitud `2.00 mm`, con longitud variable por espacio de cuerda.
  - *Zigzag / Zigzag Doble:* Espaciado `2.00–4.00 mm`, longitud `3.60 mm`, inclinación configurable.
  - *Tatami / Tatami Doble:* Espaciado `2.00–3.00 mm`, longitud `3.60 mm`, ángulo perpendicular (`90°`) o trama cruzada (`45° / 135°`) respecto a la cobertura.
- **Compensación de Tire (`Pull Compensation`):** Expansión perpendicular al ángulo de puntada: `0.20 mm` (dril/algodón), `0.35 mm` (camiseta), `0.40 mm` (vellón/jersey), `0.20–0.30 mm` (letras). Incluye ajuste constante de `Anchura de columna`.
- **Conectores, Amarres y Recortes:**
  - `Juntura más cercana (Closest Join)`: Calcula automáticamente puntos de Entrada/Salida óptimos entre objetos consecutivos.
  - `Amarre Inicial (Tie-in)`: 4 puntadas internas tras recorte o cambio de color.
  - `Amarre Final (Tie-off)`: Insertado antes de recortes/cambios de color mediante 3 métodos (puntadas cortas entre últimas dos líneas, ida/vuelta en última línea, o división en tercios de la penúltima línea).
  - `Recorte (Trim)`: Automático cuando el conector supera el umbral configurado (ej. `> 3.0 mm` o `12.7 mm`).
  - `Corrido de desplazamiento`: Longitud `1.0–3.0 mm` para traslados ocultos.
- **Ramificación Automática (`Auto-Branching`):** Agrupa objetos compatibles del mismo color (`Corrido`, `Columna A/B/C`, `Relleno/Giro Complejo`), reordena y minimiza conectores entre ellos, unifica Entry/Exit y permite aplicar un único refuerzo continuo.

## 5. Motor de Tipografía Industrial (`Lettering`) y Lotes
- **Estructura de Alfabetos y Conversión TTF/OTF:**
  - Cada carácter se almacena como conjunto paramétrico de trazos (`Columna A/B` con trazos de giro o `Relleno complejo`) con altura de referencia (típica `20–40 mm`), línea de base y puntos de ancho.
  - Descomposición de glifos vectoriales (TrueType/OpenType): detección de esquinas (`120°`), ángulo de ruptura (`75°`), fracción de esquina (`0.60`), separación de serifas y creación automática de solapes en cruces en `'T'` (`0.3 mm`, o hasta 1/3 del ancho del trazo) y uniones en `'O'` (`1` fila), evitando superponer más de 2 trazos en el mismo punto.
  - **Glifos Refinados por Rango de Altura:** Variantes geométricas de un mismo carácter condicionadas por su altura final (ej. abrir trazos internos en alturas `< 10 mm`).
- **Líneas de Base, Formato y Envolturas:**
  - Líneas de base: `Línea libre`, `Línea fija` (con auto-ajuste por *Espaciado*, *Anchura*, *Tamaño proporcional* o combinaciones), `Arco horario/antihorario`, `Círculo/Elipse`, `Cualquier forma`, `Vertical` y `Predefinido` (3 bloques para logotipos).
  - Controles: Altura (`5–200 mm`), ancho porcentual, inclinación cursiva (`±45°`), justificación (izq/centro/der/total), orientación relativa a línea de base o diseño, y deformaciones (`Envolturas`: *Puente*, *Banderín*, *Perspectiva*, *Rombo*).
- **Espaciado, Refuerzo y Secuencia Tipográfica:**
  - `Kerning automático` por tabla de pares + `Espaciado automático` según conteo de caracteres (`2` a `6+` letras).
  - **Refuerzo por altura de letra:** `< 5 mm` sin refuerzo; `6–10 mm` *Corrido centrado*; `> 10 mm` *Corrido de borde* aplicado **por forma completa** (`Por forma`).
  - **Secuencia y Juntura:** Orden *En línea*, *Centro hacia afuera* (para gorras) y *Línea por línea*; unión por *Juntura más cercana*, *Juntura inferior* (oculta saltos en toallas) o *Como digitalizado*.
- **Producción por Lotes (`Team Names`):** Plantilla base + variables tabuladas (`.CSV`/`.TXT` con columnas de metadatos como talla) exportables como archivo único con paradas, archivos individuales o matriz agrupada por color con inicio/fin `Centro-Centro`.

## 6. Geometría Avanzada, Reconocimiento Inverso y UX de Taller
- **Operaciones Booleanas y Corte:** `Soldar`, `Aplanar` (traslape `0.00–5.00 mm`, base `0.50 mm`), `Intersecar`, `Excluir`, `Frente-Fondo`, `Fondo-Frente`, `Dividir`, `Cuchillo` manual/automático y `Eliminar traslapes`.
- **Contornos, Desplazamientos y Suavizado:** Offsets positivos, negativos (`-1.50 mm`) y múltiples desde objetos cerrados o abiertos; creación/relleno de agujeros; **Suavizado de curvas** (`Precisión` ej. `1.00 mm`) para reducir nodos redundantes en vectores importados (`.SVG`, `.EPS`, `.DXF` en mm/in con opción *Aplanar*).
- **Reconocimiento Inverso de Puntadas (`Stitch Recognition`):** Reconstruye objetos paramétricos desde archivos de máquina agrupando bloques por rangos de espaciado (`Tatami` `0.3–3.0 mm`, `Satín` `0.1–2.0 mm`), longitud máxima de `Corrido` (`7.0 mm`, variación `50%`), redondeo de parámetros (`0.05 mm` espacio / `0.20 mm` longitud) y detección de bordes dentados.
- **Estimación de Producción y Ficha Técnica:** Cálculo de metraje de hilo superior y bobina (ajustado por grosor de tela y factor por tipo de puntada: `100%` mixto, `125%` tatami/corrido, `65%` satín; tensión física estándar `2/3` hilo superior vs. `1/3` bobina) y tiempos de ejecución por perfil de máquina (RPM alta/baja, umbral de velocidad lenta en puntadas largas, segundos por recorte y cambio de color).
- **Herramientas de Entrada, Reforma (`Reshape`) y Atajos de Producción:**
  - Ratón: Clic izquierdo = nodo esquina; Clic derecho = nodo curvo; `Ctrl` = restricción `15°`; `Retroceso` = borrar último nodo; `Enter` = cerrar y generar puntadas (`G`); `Barra espaciadora` = alternar relleno/corrido u omitir última puntada en columnas.
  - Herramientas: `F2` Giro complejo, `F3` Relleno complejo, `F4` Columna A, `F5` Columna B, `F6` Columna C, `F7` Apliqué, `F8` Corrido, `F9` Corrido triple, `Shift+I` Satín, `Shift+M` Tatami, `A` Letras, `U` Refuerzo, `I` Ramificar, `J` Juntura más cercana, `Ctrl+Shift+E` Eliminar traslapes.
  - `Reshape` (`H`): Nodos (intercambiables esquina/curva con `Barra espaciadora`), manejadores Bézier, líneas de ángulo (`Ctrl+H`), Entry (verde) y Exit (cruz roja). En `Columna C`: arrastre = ancho, `Alt` = desplazamiento asimétrico, `Mayús` = ángulo.
  - Auditoría: `T` (TrueView 3D vs. técnico), `S` (puntadas), `L` (límites), `.` (penetraciones), `Shift+C` (conectores), `Shift+F` (funciones), `D` (imagen fondo atenuada), `M` (medir en mm), `Shift+R` (simulador de cosido), `Alt+0` (zoom al aro).

## 7. Copiloto Adaptativo Local (Diferenciador)
- **Operación:** Parte de las reglas físicas deterministas anteriores y registra localmente (SQLite) cada ajuste que realiza el digitalizador sobre los valores propuestos antes de guardar.
- **Vector de Entrada:** Clase de objeto, área ($\text{mm}^2$), perímetro ($\text{mm}$), ancho mínimo/medio/máximo, curvatura máxima, adyacencia/solapamiento con otros bloques y perfil de tela activo.
- **Predicciones Aprendidas:** Tipo de puntada, multiplicador de densidad, compensación de tire, combinación de capas de *Underlay*, ángulos de puntada y orden de secuenciación en la Lista Color-Objeto.