# Guardrails de Arquitectura, Física de Bordado y Calidad de Código

Este documento define las restricciones inviolables del proyecto. Todo agente, copiloto o colaborador debe verificar estas reglas antes de proponer o escribir código.

---

## 1. Arquitectura y Separación de Responsabilidades

* **Aislamiento estricto de `core-geom`:**
  * `core-geom` es una librería matemática y geométrica pura.
  * **PROHIBIDO** importar crates de interfaz gráfica (`iced`, `wgpu`), acceso a archivos de sistema operativo (`std::fs`), bases de datos (`rusqlite`) o red dentro de `core-geom`.
  * Toda entrada y salida de `core-geom` debe operar mediante estructuras de datos en memoria y unidades en milímetros (`f64` o `f32` según precisión requerida).
* **Flujo de dependencias unidireccional:**
  * `core-geom` $\leftarrow$ `io-formats`
  * `core-geom` $\leftarrow$ `smart-assist`
  * `core-geom` + `io-formats` + `smart-assist` $\leftarrow$ `studio-ui`
  * **PROHIBIDO** crear dependencias circulares o que `io-formats` y `smart-assist` dependan entre sí directamente.
* **No bloqueo del hilo de interfaz (`studio-ui`):**
  * Ningún cálculo de generación de puntadas, operaciones booleanas complejas, parsing de archivos o entrenamiento de modelos puede ejecutarse de forma síncrona en el hilo principal de renderizado de `iced`. Todo trabajo pesado se delega a hilos de trabajo (*worker threads*) mediante canales asíncronos.

---

## 2. Física del Bordado Industrial (Seguridad de Máquina y Tela)

Ningún algoritmo de generación o modificación de puntadas puede violar los límites físicos de una máquina bordadora industrial:

* **Longitud mínima de puntada (`0.30 mm – 0.40 mm`):**
  * **PROHIBIDO** emitir puntadas normales consecutivas con desplazamiento menor a `0.30 mm` (umbral predeterminado `0.40 mm`). Las puntadas microscópicas provocan nidos de hilo, atascos en el cangrejo y rotura de aguja.
  * Excepción única: Funciones vacías explícitas de control de máquina (`Empty Stitch` / `Empty Jump` en `(0.0, 0.0)`), las cuales deben preservarse intactas.
* **Longitud máxima de puntada y salto:**
  * En formato **Tajima (`.DST`)**, ningún paso individual puede exceder **`12.1 mm`** en los ejes $X$ o $Y$ (límite físico de codificación ternaria).
  * En formato **Melco/Barudan (`.EXP`)**, ningún paso individual puede exceder **`12.7 mm`**.
  * Toda puntada Satén que supere **`7.00 mm`** (o el límite configurado del objeto) debe pasar obligatoriamente por **División Automática (`Auto Split`)** o convertirse en secuencia de **Saltos (`Auto Jump`)**.
* **Prevención de amontonamiento en curvas y esquinas:**
  * En columnas Satén con curvas pronunciadas o esquinas agudas (`< 45°`), el motor debe aplicar **Acortamiento (`Shortening`)**, **Espaciado Fraccional** o **Esquinas Inteligentes (`Mitra` / `Gorra`)** antes de emitir las puntadas.
* **Integridad de amarres (`Tie-in` / `Tie-off`):**
  * Todo inicio de objeto tras un corte (`Trim`) o cambio de color debe incluir amarre inicial, y todo fin de objeto previo a un corte debe incluir amarre final para evitar que el bordado se descosa al lavar la prenda.

---

## 3. Gobernanza del Copiloto IA Local (`smart-assist`)

* **Rol exclusivamente paramétrico (Determinismo garantizado):**
  * **PROHIBIDO** que el modelo de IA genere coordenadas crudas de puntadas $(X, Y)$ directamente.
  * El modelo únicamente predice **parámetros de configuración** (tipo de puntada recomendado, espaciado/densidad en mm, compensación de tire en mm, capas de *underlay*, ángulos y orden de secuenciación) que luego ejecuta el motor determinista `core-geom`.
* **Privacidad y ejecución 100% local:**
  * **PROHIBIDO** realizar llamadas de red, telemetría externa o subida de diseños/pesos a servidores en la nube. Todo el almacenamiento (SQLite) y aprendizaje incremental ocurre localmente en el equipo del usuario.
* **Prioridad de seguridad física sobre predicción:**
  * Si una predicción del modelo aprendido viola un límite físico (por ejemplo, sugiere una densidad excesiva para una columna estrecha), las reglas físicas base (*priors* deterministas) tienen prioridad absoluta y acotan el valor.

---

## 4. Estándares de Ingeniería en Rust

* **Manejo estricto de errores:**
  * **PROHIBIDO** usar `.unwrap()` o `.expect()` en código de librería (`core-geom`, `io-formats`, `smart-assist`). Todos los errores deben modelarse con enums tipados usando `thiserror` y propagarse con `Result<T, E>`.
  * El uso de `anyhow` queda restringido al binario `studio-ui` y a pruebas/herramientas CLI.
* **Cero advertencias de compilación:**
  * Todo código nuevo debe pasar `cargo check --workspace`, `cargo test --workspace` y `cargo clippy --workspace -- -D warnings` antes de considerarse listo.
* **Propiedad intelectual (Clean Room Design):**
  * **PROHIBIDO** copiar código fuente descompilado, tablas binarias propietarias cifradas o activos comerciales con copyright (como fuentes `.ESA` o muestras `.EMB` comerciales). Toda la lógica geométrica y matemática se implementa desde cero siguiendo las especificaciones funcionales del SRS.

  ## 5. Flujo de Trabajo GitFlow y Reglas de GitHub

Todo desarrollo (humano o asistido por IA en Antigravity) debe seguir estrictamente GitFlow vinculado a *Issues* de GitHub:

### Estructura de Ramas
- **`main`**: Código estable de producción / releases etiquetados (`v0.1.0`, `v0.2.0`). **PROHIBIDO** hacer commits directos o merges desde ramas `feature/*`. Solo recibe merges desde `release/*` o `hotfix/*`.
- **`develop`**: Rama de integración continua. Todo el trabajo diario converge aquí mediante Pull Requests (PR) verificados.
- **`feature/<issue-id>-<descripcion-corta>`**: Creada siempre desde `develop` para resolver un único Issue (ej. `feature/02-dst-binary-parser`). Se fusiona de vuelta a `develop` con `--no-ff` o *Squash and Merge* y luego se elimina.
- **`release/vX.Y.Z`**: Creada desde `develop` al completar todos los Issues de un Milestone. Solo admite correcciones de bugs, ajuste de versiones y documentación antes de fusionarse a `main` y `develop`.
- **`hotfix/vX.Y.Z-<descripcion>`**: Creada desde `main` únicamente para corregir fallos críticos en una versión publicada; se fusiona tanto a `main` como a `develop`.

### Convención de Commits (Conventional Commits)
Formato obligatorio: `<tipo>(<scope>): <descripción imperativa> (#<issue>)`
- **Tipos permitidos:** `feat`, `fix`, `refactor`, `test`, `docs`, `perf`, `chore`.
- **Scopes permitidos:** `core-geom`, `io-formats`, `smart-assist`, `studio-ui`, `agent`, `ci`.
- **Ejemplo:** `feat(io-formats): implement Tajima DST ternary decoder and writer (#2)`

### Reglas de Ejecución por Issue
1. **Ningún código sin Issue:** Antes de abrir una rama `feature/`, debe existir el Issue correspondiente en GitHub con sus criterios de aceptación claros.
2. **Un Issue = Una Rama = Un PR:** No mezclar cambios de `core-geom` con cambios experimentales de `studio-ui` en el mismo PR, salvo que el Issue lo especifique explícitamente.
3. **Verificación previa al PR:** Antes de fusionar a `develop`, deben pasar sin errores ni advertencias:
   - `cargo test --workspace`
   - `cargo clippy --workspace -- -D warnings`
   - `cargo fmt --check`