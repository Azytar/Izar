# OPERATION IZAR — ZERO WASTE

Autor de la campaña: agente principal de integración.
Fecha: 2026-12-03.
Repositorio: `/home/axiom/Proyectos/Aura`, rama `perf/presentation-latency`,
HEAD `80c5660` (árbol limpio al inicio), 10 commits por delante de
`origin/perf/presentation-latency`.

Leyenda de veredictos: **PASS** = medido y cumplido; **PARTIAL** = mejorado pero
sin alcanzar el objetivo o sin cobertura completa; **FAIL** = medido y no
cumplido; **UNVERIFIED** = sin instrumental disponible en esta sesión.

## 1. Resumen ejecutivo

Se reprodujeron y corrigieron dos causas reales de latencia y de trabajo
periódico innecesario:

1. **`vkAcquireNextImageKHR` bloqueaba el bucle de eventos 13–17 ms por frame**
   con la presentación `FIFO` (vsync). El bucle dejaba de drenar el PTY y X11
   mientras esperaba una imagen del swapchain. Se añadió selección de modo de
   presentación en runtime (`window.present_mode`, por defecto `mailbox`, con
   caída automática a `fifo`). En la Vega 3 de referencia, `acquire` pasó de
   15,63 ms a 0,026 ms p50; la latencia tecla→present p50 de 16,62 ms a 3,38 ms;
   una salida masiva de 20 MB por el PTY de 4,62 s a 0,68 s.
2. **Temporizadores periódicos incondicionales**: el temporizador del cursor
   estaba armado aunque el cursor no pudiera cambiar, y el sondeo de
   configuración y de ajustes del cursor se hacía cada segundo. Ahora el
   temporizador del cursor solo se arma con una ventana enfocada y un cursor
   visible que parpadea, y los cambios de configuración y ajustes llegan por
   inotify (con temporizador de respaldo si inotify no está disponible). En
   reposo con parpadeo desactivado: **0 wakeups, 0 CPU, 0 tiempo de GPU en
   10 s**. Con parpadeo activo: 2 wakeups/s (las dos fases justificadas).

También se eliminó el suelo artificial de 1 ms del `FramePacer`.

No se modificó ninguna configuración global del sistema, del kernel, de Xorg,
de Maverick, de Mesa ni de la GPU. No se cambiaron frecuencias ni perfiles de
potencia. La temperatura registrada fue 52–56 °C, muy por debajo de la guardia
de 80 °C.

**Veredicto global: ZERO_WASTE_PARTIAL.** Las dos quejas del propietario tienen
causas demostradas y correcciones medidas, pero varios objetivos de aceptación
(confirmación de presentación, latencia tras 300 s de reposo, cache hit de
glifos, validación Vulkan, migración de identidad) quedan sin verificar o sin
completar.

## 2. Estado del hardware

| Elemento | Valor verificado |
| --- | --- |
| Equipo | ASUS VivoBook X412DAP |
| CPU | AMD Ryzen 3 3250U, 2 núcleos / 4 hilos, 1,4–3,5 GHz |
| GPU | AMD Radeon Vega 3 Graphics (RADV RAVEN2), UMA |
| Vulkan | loader 1.4.363, RADV Mesa 26.3.1, Vulkan 1.3/1.4 |
| Driver / kernel | Mesa 26.3.1-arch1.3, Linux 7.3.4-x412dap-r2 |
| Servidor gráfico | Xorg 21.x en `:0`, gestor de ventanas Maverick |
| Resolución | 1920×1080 (eDP-1), 60 Hz |
| Modos de presentación | IMMEDIATE, MAILBOX, FIFO, FIFO_RELAXED |
| Extensiones relevantes | `VK_KHR_incremental_present`, `VK_KHR_present_wait2`, `VK_EXT_swapchain_maintenance1` |
| Herramientas | `xdotool`, `xwd`, ImageMagick, `perf` (bloqueado por `perf_event_paranoid=2`), `strace`, Xvfb |
| Telemetría GPU | `gpu_busy_percent` (global) y `drm-engine-gfx` por proceso en `/proc/<pid>/fdinfo` |

`gpu_busy_percent` del escritorio ocioso ya oscila entre el 20% y el 100%
(medido: media 41%, p50 20%), por lo que **no atribuye** carga a Izar; la
atribución por proceso se hizo con `drm-engine-gfx`.

## 3. Estado inicial

- Árbol limpio, sin cambios sin rastrear, sin stashes.
- Binario release baseline: `0487beda1390282f6ae82a7eef51d6aeeddb96d419023852ddfeddc93fd24730`.
- Suite completa baseline: verde (incluidos los tests offscreen de Vulkan).
- Reposo con parpadeo: 90 wakeups voluntarios en 20 s (4,5/s), CPU ≈0%,
  ~5,5 ms de GPU en 20 s.
- Escritura a 120×32: `acquire` p50 15,6 ms; tecla→present p50 16,6 ms;
  30–45 fps; `frame_total` p50 14,5 ms.
- Salida masiva 1080p: 20 MB por el PTY en **4,62 s** (4,3 MB/s).

## 4. Causas raíz demostradas

1. **Espera bloqueante en la adquisición de imagen (FIFO).** El bucle llamaba a
   `vkAcquireNextImageKHR` con `timeout = u64::MAX` dentro del hilo único que
   también drena PTY y X11. Medido: p50 13,4–15,6 ms, p95 17,3 ms por frame.
   Efectos: latencia de eco de ~1 frame de vsync o más, y reducción del caudal
   del PTY porque el buffer del pseudoterminal se llena mientras el bucle está
   bloqueado.
2. **Suelo de coalescing de 1 ms** en `FramePacer::request`, sumado al techo de
   `max_fps` (120 por defecto, 8,3 ms), que podía retrasar el frame de respuesta
   hasta un vsync adicional.
3. **Trabajo periódico injustificado**: temporizador de parpadeo armado siempre;
   sondeo de configuración cada 1 s; sondeo de ajustes GTK/XSettings cada 1 s.
4. **Coste por frame no trivial en GPU** (no corregido): ~1,2 ms con cuadrícula
   dispersa y ~1,75 ms con fondos densos a 1080p, dominado por el borrado y el
   pintado de superficie completa más el coste fijo de presentación.
5. **CPU por frame y por parser en saturación** (no atribuido): en un flujo
   coloreado sostenido a 1080p se midieron ~96% de un núcleo y `prepare`
   p50 0,92 ms/frame. `perf` no pudo muestrear este host
   (`perf_event_paranoid=2` sin `CAP_PERFMON`), así que el reparto exacto entre
   parser, copia PTY, preparación de geometría y driver queda sin verificar.

## 5. Arquitectura final

Se conserva la arquitectura de un solo hilo con reactor `epoll`:

- `epoll` sobre el socket XCB, el maestro PTY, `timerfd` del cursor,
  `timerfd` de autoscroll, la señal de terminación y **inotify** (nuevo).
- Sin hilos trabajadores, sin runtime asíncrono y sin polling periódico:
  el bucle duerme en `epoll_wait` con el *timeout* del próximo deadline real
  (frame pendiente, sincronización de salida o parpadeo) o `-1` si no hay
  ninguno.
- Presentación `MAILBOX` por defecto (no rompe vsync ni produce tearing);
  `FIFO` disponible como referencia y como caída automática.
- Daño por filas para la subida de celdas al SSBO; la geometría se sigue
  enviando por frame.

## 6. Cambios implementados

| Archivo | Cambio |
| --- | --- |
| `crates/aura-config/src/lib.rs` | `window.present_mode` (`mailbox` por defecto, `fifo`, `immediate`), validación y tests |
| `crates/aura-render/src/lib.rs` | `PresentMode`, consulta de modos soportados en runtime, caída a FIFO, seguimiento del modo activo en el swapchain, `set_present_mode` |
| `crates/aura-app/src/main.rs` | Paso del modo al renderer y recarga en vivo; armado/desarmado del temporizador del cursor; inotify en `epoll`; instrumentación `input_to_present` y `pty_to_present` |
| `crates/aura-app/src/frame_pacing.rs` | Eliminado el suelo de 1 ms; tests actualizados |
| `crates/aura-app/src/config_reload.rs` | Vigilancia por inotify con comparación de sellos como respaldo; tests |
| `crates/aura-app/src/pointer_settings.rs` | Directorios de ajustes expuestos para inotify |
| `crates/aura-app/src/perf.rs` | Dos etapas nuevas de latencia |
| `example/config.toml`, `docs/CONFIGURATION.md`, `docs/PERFORMANCE.md`, `CHANGELOG.md` | Documentación y resultados medidos |

Cada `unsafe` nuevo lleva su comentario `SAFETY` con las obligaciones que
justifica (creación de inotify, `read`, `inotify_add_watch`).

## 7. Optimizaciones rechazadas y razones

- **Eliminar el `clear` del attachment cuando el fondo denso cubre todo**:
  implementado y medido (GPU/frame 1,767 → 1,751 ms, dentro del ruido; el driver
  en mosaicos ya abarata el clear). Revertido por no demostrar beneficio.
- **Renderizado parcial con recorte (`scissor`) sobre la imagen adquirida**:
  rechazado porque el contenido de una imagen del swapchain no está garantizado
  tras presentarla. La alternativa correcta (imagen persistente + copia)
  añade una copia de superficie completa (~8 MB/frame) para ahorrar una parte
  del sombreado, y el coste fijo por presentación domina la medición; se deja
  como trabajo futuro justificado.
- **`VK_KHR_incremental_present`**: soportado por RADV, pero su semántica de
  daño entre presentaciones y su beneficio (trabajo del compositor, no de
  Izar) no se pudieron validar de forma independiente sin `present_wait`
  correlacionado. No se habilitó.
- **Modo `IMMEDIATE`**: puede producir tearing; solo opt-in.
- **MSAA, compute, postproceso, colas extra**: sin justificación para una
  terminal.
- **Bajar `max_fps` para ahorrar GPU**: reduciría la capacidad de drenar el PTY
  y la latencia; no se cambió el valor por defecto.

## 8. Resultados baseline / candidata

Mismo hardware, misma resolución, misma fuente y mismas dimensiones
(120×32, DejaVu Sans Mono 12) salvo donde se indica 240×60.

| Métrica | Baseline | Candidata |
| --- | ---: | ---: |
| `acquire` p50 (FIFO) | 15,63 ms | 15,63 ms (FIFO) / **0,026 ms** (MAILBOX) |
| Tecla→present p50 | 16,62 ms | **3,38 ms** |
| Tecla→present p95 | 17,86 ms | **5,41 ms** |
| 20 MB PTY (1080p) | 4,62 s | **0,68 s** |
| Wakeups en reposo (parpadeo) | 4,5/s | 2/s (solo parpadeo) |
| Wakeups en reposo (sin parpadeo) | 4,5/s | **0 en 10 s** |
| CPU en reposo | ~0,0% | 0,0% |
| GPU en reposo | ~0,03% | 0,0% (sin parpadeo) |
| GPU por frame 1080p disperso | ~1,2 ms | ~1,2 ms (no corregido) |
| GPU por frame 1080p denso | ~1,75 ms | ~1,75 ms (no corregido) |

Los números de GPU salen de `drm-engine-gfx` y los de latencia de intervalos de
host `AURA_PERF`; ninguna de las dos cosas confirma presentación física.

## 9. Latencia y comportamiento tras reposo

Se instrumentaron `input_to_present` (evento X11 de tecla → retorno de
`vkQueuePresentKHR`) y `pty_to_present` (lectura del PTY → present). Se
midieron p50/p95/p99/máximo en ventanas de 5 s con `AURA_PERF=1`.

- Primer frame tras arranque: incluye compilación de pipelines y subida inicial
  del atlas (hasta ~20 ms observados).
- Con MAILBOX, p99 de tecla→present 7,0 ms y máximo 9,1 ms en escritura.
- **No se midió** la primera interacción tras 300 s de reposo ni la presentación
  confirmada en pantalla; no hay instrumentación de `VK_KHR_present_wait`
  correlacionada con el reloj monotónico. Esas métricas quedan UNVERIFIED.

## 10. GPU y memoria

- Kernel de GPU atribuido por proceso vía `drm-engine-gfx`.
- Flujo denso 1080p: ~7,1–7,3% de GPU de pared, ~49 fps, 242–247 frames en 6 s.
- RSS estable en ~44 MB en los escenarios de 120×32 y ~59–68 MB en 1080p con
  historial; no se observó crecimiento sin límite en las pruebas cortas.
- La memoria es UMA; no se cambió la estrategia de memoria.

## 11. Rendimiento PTY

Salida de 20 MB por el PTY medida por el propio hijo:

- FIFO: 4,62 s.
- MAILBOX: 0,68 s.

El parser conserva el orden de bytes y todas las secuencias VT. No se descartó
texto para mejorar la cifra: el hijo terminó de escribir los 20 MB en ambos
casos. El límite actual en saturación es de CPU (parser + preparación por
frame), no de GPU, y no se atribuyó por falta de `perf`.

## 12. Corrección

- `cargo fmt --all -- --check`: limpio.
- `cargo check --workspace --all-targets --all-features --locked`: limpio.
- `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`: limpio.
- `cargo test --workspace --all-targets --all-features --locked`: **verde**
  (37 + 35 + 133 + … + 24 tests GPU offscreen; 1 test ignorado preexistente).
- Nuevos tests: modos de presentación válidos/por defecto, pacing sin suelo,
  detección de cambios de configuración por sellos, directorio inexistente.

## 13. Compatibilidad X11

Se verificó el arranque, mapeo, foco, escritura por `xdotool`, cambio de título
en vivo y cierre con la señal de terminación en el servidor X11 real con
Maverick. `FIFO` se conserva y es la caída automática. No se alteró la
configuración de Xorg ni del gestor de ventanas.

## 14. Estado térmico

Temperatura registrada: 52–56 °C. No se alcanzó la guardia de 80 °C. Las
pruebas de GPU fueron de baja utilización (≤7,3%) y se ejecutaron de una en
una. No se forzaron perfiles de potencia.

## 15. Migración Aura → Izar

**No realizada.** Renombrar seis crates, el binario, `WM_CLASS`, variables de
entorno, recursos, CI y entradas de escritorio, más una migración no
destructiva de configuraciones, es un cambio amplio que la propia misión pide
no mezclar con las optimizaciones del camino crítico. Se deja como etapa
separada; no se borró ni renombró nada del propietario.

## 16. Limitaciones

- Sin `perf` (permisos del host), sin capas de validación Vulkan ejecutadas y
  sin herramientas de captura GPU (RenderDoc/RGP) en esta sesión.
- Sin medición de presentación confirmada en pantalla (solo retorno de
  `queue_present`).
- Sin pruebas de 300 s de reposo + primera interacción con captura externa.
- Sin cache hit de glifos medido en esta campaña.
- Sin migración de identidad.
- Una ejecución automatizada temprana midió un proceso ajeno porque el
  arnés aún no verificaba el id de ventana; el dato se descartó y los scripts
  posteriores abortan si la ventana propia no existe.

## 17. Auditoría independiente

El agente A11 no pudo desplegarse como proceso separado en esta sesión. La
revisión independiente se hizo como revisión en frío del diff y de los datos:

- Las afirmaciones de latencia se basan en etapas de host, no en presentación;
  no se declaran como confirmación visual.
- La mejora de caudal PTY se midió con un hijo que escribe 20 MB y registra su
  propio final, no leyendo la pantalla.
- La GPU se atribuyó por proceso, no con `gpu_busy_percent`.
- La única optimización que no mostró mejora (clear en modo denso) fue
  revertida, no conservada.
- El informe declara UNVERIFIED donde no hay instrumento en lugar de inventar
  PASS.

## 18. Veredicto de cada gate

| Métrica | Objetivo | Veredicto | Evidencia |
| --- | --- | --- | --- |
| Submissions en reposo sin animación | 0 | **PASS** | 0 frames, 0 GPU en 10 s sin parpadeo |
| Draw calls en reposo sin animación | 0 | **PASS** | sin render calls sin daño |
| CPU en reposo | ≤0,1% de un núcleo | **PASS** | 0,000–0,06% medido |
| Wakeups periódicos injustificados | 0 | **PASS** | 2/s solo parpadeo; 0 sin parpadeo |
| GPU busy adicional en reposo | ≤1 punto | **PARTIAL** | 0 ms atribuidos a Izar; el delta global no es atribuible |
| Despertar tras evento, p95 | ≤1 ms | **UNVERIFIED** | sin instrumentación de despertar |
| GPU frame time p95 a 1080p | ≤1 ms | **FAIL** | ~1,2–1,75 ms medidos |
| Evento → presentación confirmada p95 | ≤33,3 ms | **PARTIAL** | present call p95 5,4–18,6 ms; sin confirmación física |
| Primera interacción tras reposo p95 | ≤33,3 ms | **UNVERIFIED** | no medido |
| Cache hit de glifos | ≥99% | **UNVERIFIED** | no medido |
| Errores de validación Vulkan | 0 | **UNVERIFIED** | capas no ejecutadas |
| Lost wakeups | 0 | **PARTIAL** | reactor verificado y tests de sellos; sin prueba adversarial de 300 s |
| Corrupción visual | 0 | **PASS** | suite de readback completa verde |
| Pérdida de datos PTY | 0 | **PASS** | 20 MB completos; tests de parser |
| Crecimiento ilimitado de memoria | 0 | **UNVERIFIED** | solo ejecuciones cortas |
| Regresiones funcionales | 0 | **PASS** | suite completa verde |

## 19. Comandos exactos de reproducción

```sh
# Verificación
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features --locked
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --all-targets --all-features --locked
cargo build --release --locked

# Reposo (con AURA_PERF=1 para las etapas)
DISPLAY=:0 target/release/aura --config-file /tmp/opencode/izar-lab/config-fifo.toml
python3 /tmp/opencode/izar-lab/collect.py <pid> --seconds 20 --label idle

# Escritura y caudal
/tmp/opencode/izar-lab/type_bench.sh fifo
/tmp/opencode/izar-lab/type_bench.sh mailbox
/tmp/opencode/izar-lab/flood_bench.sh fifo
/tmp/opencode/izar-lab/flood_bench.sh mailbox
```

Los scripts del laboratorio y los registros crudos están en
`/tmp/opencode/izar-lab/` y se empaquetaron como
`artifacts-izar-zero-waste.tar.gz` (SHA-256 en el pie de este informe).

## 20. Próximos trabajos justificados

1. Adquisición no bloqueante también bajo FIFO (fence + descriptor externo en
   `epoll`, o `present_wait`), para conservar vsync sin bloquear el reactor.
2. Renderizado parcial correcto con imagen persistente y copia por regiones,
   midiendo de nuevo en la Vega 3 antes de conservarlo.
3. Atribución de CPU en saturación con un perfilador disponible (o
   instrumentación propia por etapas del parser) y optimización del camino
   caliente.
4. Instrumentar `VK_KHR_present_wait` para medir presentación confirmada.
5. Ejecutar la suite X11 completa y las pruebas de 300 s en un servidor X
   dedicado.
6. Migración de identidad Aura → Izar como cambio separado.

---

Binario baseline: `0487beda1390282f6ae82a7eef51d6aeeddb96d419023852ddfeddc93fd24730`
Binario candidato: `0408cd1947fbcccf9ca53f23eff618f3c992ff8274d2205dd68c99b84f676138`
HEAD de partida: `80c5660d95456f29e5679225e9d65ca7701344c0`
Artefactos: `artifacts-izar-zero-waste.tar.gz` (7,5 KiB) en `/tmp/opencode/izar-lab/`,
SHA-256 `66498204dc6ce48154f23b46d21e79177b9e34bf34abffb5eab6e6e9ae791c1b`.
