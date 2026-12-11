# Guía de Contribución — StitchForge Studio

Gracias por tu interés en contribuir a **StitchForge Studio**. Para mantener la calidad industrial del motor de bordado y un historial limpio, sigue estas reglas en cada contribución.

---

## 1. Flujo de Trabajo (GitFlow)

1. **Revisa o abre un Issue:** Todo cambio debe estar vinculado a un Issue existente en `docs/ROADMAP_ISSUES.md` o en la pestaña **Issues** de GitHub.
2. **Crea una rama desde `develop`:**
   * Nunca hagas commits directos en `main` ni en `develop`.
   * Formato de rama: `feature/<id>-<descripcion-corta>`, `fix/<id>-<descripcion>` o `docs/<descripcion>`.
   ```bash
   git checkout develop
   git pull origin develop
   git checkout -b feature/02-dst-parser-writer
   ```
3. **Activa los Git Hooks:** Al ejecutar `cargo test --workspace`, `cargo-husky` instala automáticamente en `.git/hooks/` las validaciones de formato, Clippy, Guardrails y *Conventional Commits*.

---

## 2. Convención de Commits

Todos los commits deben seguir **Conventional Commits** con los *scopes* del proyecto:

```text
<tipo>(<scope>): <descripción breve en imperativo> (#<issue>)
```

* **Tipos:** `feat`, `fix`, `refactor`, `test`, `docs`, `perf`, `chore`, `ci`
* **Scopes:** `core-geom`, `io-formats`, `smart-assist`, `studio-ui`, `agent`, `ci`, `deps`, `workspace`
* **Ejemplo:** `feat(core-geom): add Auto Spacing interpolation table for satin columns (#5)`

---

## 3. Estándares Técnicos y Guardrails Obligatorios

Antes de abrir un Pull Request hacia `develop`, verifica que se cumplan las reglas definidas en `.agent/controls/GUARDRAILS.md`:

* **Aislamiento de `core-geom`:** Prohibido importar crates de UI (`iced`, `wgpu`), sistema de archivos (`std::fs`), red o SQLite dentro de `core-geom`.
* **Manejo de errores:** Prohibido usar `.unwrap()` o `.expect()` en código de producción dentro de `core-geom`, `io-formats` y `smart-assist`. Usa `thiserror` y propaga `Result<T, E>`.
* **Física de bordado:** Ningún algoritmo puede emitir puntadas normales `< 0.30 mm` ni superar `12.1 mm` por paso en `.DST`.
* **Limpieza:** El código debe pasar sin advertencias:
  ```bash
  cargo fmt --all -- --check
  cargo clippy --workspace --all-targets -- -D warnings
  cargo test --workspace
  ```

---

## 4. Diseño Clean Room (Propiedad Intelectual)

No envíes código descompilado, tablas binarias extraídas de software comercial ni fuentes/diseños propietarios con derechos de autor (`.ESA`, `.EMB` comerciales). Toda contribución debe ser implementación original o basada en especificaciones abiertas.