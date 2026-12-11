# StitchForge Studio

Suite CAD/CAM libre (*open source*) para digitalización de bordado industrial desarrollada en **Rust**. Combina un motor geométrico determinista de precisión milimétrica con un copiloto de IA local (*privacy-first*) que aprende las preferencias de densidad, compensación y refuerzos de cada digitalizador.

---

## Estado Actual del Proyecto

* **Fase:** `Milestone 1 (v0.1.0-alpha)` — Infraestructura del workspace, gobernanza y motores base.
* **Completado:**
  * Estructura modular en *Cargo Workspace* (`core-geom`, `io-formats`, `smart-assist`, `studio-ui`).
  * Especificación Técnica Maestra (`SRS v1.0`) y documentos de diseño funcional (`docs/ftd/`).
  * Contexto estructurado para desarrollo asistido por IA (`.agent/`).
  * Flujo GitFlow, GitHub Actions CI (`rustfmt`, `clippy`, `test`) y hooks locales automáticos (`cargo-husky`).
* **En progreso:**
  * Implementación de estructuras base de puntadas y límites físicos (`core-geom/src/stitch.rs` — Issue #1).
  * Parser y escritor binario Tajima `.DST` (`io-formats/src/dst.rs` — Issue #2).

---

## Arquitectura del Workspace

```text
stitchforge-studio/
├── crates/
│   ├── core-geom/       # Motor matemático puro (Run, Satín, Tatami, Underlay, Pull Comp)
│   ├── io-formats/      # Lectura/escritura binaria (.DST, .EXP) y formato nativo (.stf)
│   ├── smart-assist/    # Copiloto IA local con persistencia en SQLite (sin nube)
│   └── studio-ui/       # Interfaz nativa acelerada por GPU (iced + wgpu)
├── docs/
│   ├── ftd/             # Functional & Technical Design por subsistema
│   └── ROADMAP_ISSUES.md# Plan de Milestones e Issues
├── .agent/              # Knowledge, Tools, Skills y Guardrails para desarrollo asistido
├── .cargo-husky/hooks/  # Hooks de Git nativos (pre-commit, commit-msg, post-commit)
└── tests/fixtures/      # Archivos reales de máquina para pruebas de validación
```

---

## Requisitos e Inicialización del Entorno

### 1. Dependencias del Sistema (Linux / Debian / Ubuntu / Mint)
Para compilar la interfaz nativa (`iced` + `wgpu`), instala las librerías de desarrollo de ventana y audio:

```bash
sudo apt-get update && sudo apt-get install -y \
  build-essential pkg-config \
  libxkbcommon-dev libwayland-dev libx11-dev \
  libxcursor-dev libxi-dev libxrandr-dev libasound2-dev
```

### 2. Clonar y Compilar
Se requiere **Rust estable (edición 2024)**.

```bash
git clone https://github.com/jharifAparicio/stitchforge-studio.git
cd stitchforge-studio

# Compilar todo el workspace
cargo check --workspace

# Ejecutar tests e instalar automáticamente los Git hooks (.cargo-husky)
cargo test --workspace
```

---

## Principios de Diseño (Clean Room & Seguridad Industrial)

1. **Seguridad física ante todo:** El motor impone límites estrictos de máquina (`0.30 mm` longitud mínima de puntada, `12.1 mm` paso máximo en `.DST`, `12.7 mm` en `.EXP`, división automática de puntadas Satén `> 7.00 mm`).
2. **IA estrictamente paramétrica:** `smart-assist` nunca genera coordenadas crudas $(X, Y)$; únicamente predice parámetros (densidad, *pull compensation*, *underlay*, ángulos) que ejecuta el motor determinista `core-geom`.
3. **Diseño Clean Room:** Implementación desarrollada desde cero a partir de especificaciones funcionales estándar de la industria textil, sin código ni activos propietarios.

---

## Contribuir y Licencia

Lee [CONTRIBUTING.md](CONTRIBUTING.md) antes de abrir un Pull Request.  
Distribuido bajo licencia **GPL-3.0-or-later** (ver `LICENSE`).