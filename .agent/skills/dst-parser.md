# Skill: Implementación de Parsers Binarios de Máquina (`.DST` / `.EXP`)

## Reglas de Codificación Tajima `.DST`
1. **Cabecera (512 bytes):** ASCII rellenado con espacios (`0x20`). Campos clave: `LA:` (nombre, 16 chars), `ST:` (conteo puntadas, 7 chars), `CO:` (cambios color, 3 chars), `+X:`, `-X:`, `+Y:`, `-Y:` (extensión en décimas de mm, 5 chars), `AX:`, `AY:` (punto final), `MX:`, `MY:`, `PD:******`, finalizado con `0x1A`.
2. **Cuerpo (3 bytes por registro):**
   - Cada paso codifica desplazamientos $(\Delta X, \Delta Y)$ en unidades de `0.1 mm` mediante sistema ternario balanceado ($\pm 1, \pm 3, \pm 9, \pm 27, \pm 81$ unidades $\rightarrow$ rango máximo $\pm 121$ unidades = `12.1 mm`).
   - **Bits de control (Byte 3):**
     - `0x03` (`0000_0011`): Puntada normal.
     - `0x83` (`1000_0011`): Salto (`Jump`).
     - `0xC3` (`1100_0011`): Cambio de color / Parada (`Stop`).
     - `0xF3` (`1111_0011`): Fin de diseño (`End`).
   - **Recorte (`Trim`):** En `.DST` estándar se codifica mediante 2 o 3 saltos consecutivos de `(0, 0)` (configurable según máquina).
3. **Validación obligatoria:** Si un desplazamiento pedido supera `12.1 mm`, dividirlo en $N$ saltos intermedios proporcionales antes de codificar los tripletes.