# FTD-01: Arquitectura del Sistema y Modelo de Datos

## 1. Topología de Crates e Hilos
- **Hilo Principal (`studio-ui`):** Ejecuta el bucle de eventos de `iced` y renderizado GPU (`wgpu`). Mantiene el estado visual de cámara (zoom, paneo, capas visibles) y la máquina de estados finitos (`FSM`) de entrada de nodos.
- **Hilo de Trabajo (`Engine Worker`):** Recibe comandos por canal (`mpsc`) desde la UI (ej. `RecalculateObject`, `ApplyBooleanOp`, `ExportMachineFile`), invoca a `core-geom` y `smart-assist`, y devuelve los buffers de puntadas listos para dibujar.

## 2. Estructuras de Datos Centrales (`core-geom`)
- `DesignDocument`: Contiene metadatos de orden, lista de `Colorway`, `FabricProfile` activo, configuración de `Hoop` (aro) y vector ordenado de `EmbroideryObject`.
- `EmbroideryObject`:
  - `id`: UUID único.
  - `geometry`: Contorno exterior cerrado/abierto + `Vec<Contour>` de agujeros internos (curvas cúbicas Bézier).
  - `stitch_lines`: Líneas de ángulo de puntada (`Vec<Line>`).
  - `entry_point` / `exit_point`: Coordenadas $(X, Y)$ ancladas al límite.
  - `params`: Parámetros de puntada (`RunParams`, `SatinParams`, `TatamiParams`, `AppliqueParams`), `UnderlayParams`, `PullCompParams` y `ConnectorParams`.
  - `cached_stitches`: `Vec<StitchCommand>` (`Stitch(x, y)`, `Jump(x, y)`, `Trim`, `ColorChange(idx)`, `Stop`, `End`).

## 3. Formato Nativo `.stf` ("Grado A")
- Serialización binaria versionada mediante `serde` + `bincode` con cabecera mágica `STF1` y checksum CRC32.