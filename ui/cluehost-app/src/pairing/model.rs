//! Lógica pura de la sección Emparejar: validación, textos, modo (reposo o escena)
//! y transiciones de estado.

use crate::selection::{pair_resolve, pair_rows, step_in, Move, PairSel};
use cluehost_proto::{Client, ErrorBody};
use serde_json::Value;
use std::time::Duration;

/// Cantidad de casillas del PIN.
pub const PIN_LEN: usize = 4;
/// Largo máximo del nombre del dispositivo, en caracteres, tras `trim`.
pub const NAME_MAX: usize = 64;
/// Cuánto se ve el éxito en la escena antes de volver al reposo.
pub const SUCCESS_FLASH: Duration = Duration::from_millis(1500);

// Textos, tal cual el mockup "Momento" y la tabla de errores del plan.
pub const NAME_LABEL: &str = "Device name";
pub const NAME_DEFAULT: &str = "Tablet";
pub const PAIR_BUTTON: &str = "Pair";
pub const LATER_BUTTON: &str = "Not now";
pub const PAIRED_OK: &str = "Done, device paired.";
pub const STAGE_HINT: &str = "Sends automatically after the 4th digit.";
pub const STAGE_BUSY: &str = "Pairing…";
pub const NAME_NEEDED: &str = "Enter a name for the device.";
pub const WAITING_TITLE: &str = "Waiting for a request";
pub const WAITING_BODY: &str = "Open Clue on your tablet and pick this PC.";
pub const OFFLINE_TITLE: &str = "Not connected to the host";
pub const OFFLINE_BODY: &str = "Check that the ClueHost service is running on this PC.";
pub const PAIRED_LABEL: &str = "Paired devices";
pub const EMPTY_LIST: &str = "No paired devices.";
pub const CONNECTED_BADGE: &str = "Connected";
pub const RENAME: &str = "Rename";
pub const UNPAIR: &str = "Unpair";
pub const UNPAIR_ALL: &str = "Unpair all";
pub const MORE: &str = "More";

/// Exactamente 4 dígitos ASCII (otros dígitos Unicode no valen).
pub fn pin_is_valid(pin: &str) -> bool {
    pin.len() == PIN_LEN && pin.bytes().all(|b| b.is_ascii_digit())
}

/// Entre 1 y 64 caracteres después de `trim`.
pub fn name_is_valid(name: &str) -> bool {
    (1..=NAME_MAX).contains(&name.trim().chars().count())
}

/// El renombre en línea se confirma solo con un nombre válido; si no, sigue abierto.
pub fn rename_can_commit(name: &str) -> bool {
    name_is_valid(name)
}

/// Pregunta del popover que confirma quitar un dispositivo.
pub fn unpair_confirm(name: &str) -> String {
    format!("Unpair {name}?")
}

/// The line under "Unpair <name>?".
pub const UNPAIR_BODY: &str = "It will need to pair again before it can stream.";
/// The question of "Unpair all".
pub const UNPAIR_ALL_TITLE: &str = "Unpair all devices?";

/// The line under "Unpair all devices?", by how many there are.
pub fn unpair_all_body(n: usize) -> String {
    if n == 1 {
        "This device will need a new PIN to pair again.".to_owned()
    } else {
        format!("All {n} devices will need a new PIN to pair again.")
    }
}

/// Texto para el usuario de un código de error del host o del transporte.
pub fn error_text(code: &str) -> &'static str {
    match code {
        "no_pending_pairing" => "There's no pairing request. Start pairing from your tablet.",
        "pin_rejected" => "That PIN doesn't match. Check it on your tablet.",
        "invalid_args" => "Check the PIN (4 digits) and the name.",
        "disconnected" | "timeout" => "Couldn't reach ClueHost.",
        _ => "Something went wrong. Check the ClueHost log.",
    }
}

/// `{"pending": bool}` de `pairing.pending`.
pub fn parse_pending(v: &Value) -> Option<bool> {
    v.get("pending")?.as_bool()
}

/// `{"clients": [...]}` de `clients.list`.
pub fn parse_clients(v: &Value) -> Option<Vec<Client>> {
    serde_json::from_value(v.get("clients")?.clone()).ok()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Message {
    Ok(&'static str),
    Error(&'static str),
}

/// Qué muestra la ventana: el marco con nav (reposo) o la escena del PIN a pantalla completa.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Reposo,
    Stage,
}

/// La línea bajo las casillas del PIN.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StageLine {
    /// Indicación tenue.
    Hint(&'static str),
    /// Llamada en curso (tenue).
    Busy(&'static str),
    /// Glifo de advertencia y texto blanco.
    Alert(&'static str),
}

#[derive(Debug, Default)]
pub struct PairingModel {
    /// Hay un dispositivo esperando el PIN.
    pub pending: bool,
    pub clients: Vec<Client>,
    /// Hay un `pairing.submit_pin` en curso.
    pub busy: bool,
    pub message: Option<Message>,
    /// El cliente del pipe está conectado al host (sin conexión no hay acciones).
    pub connected: bool,
    /// El pedido se cerró con "Not now" o Esc. No hay rechazo en el protocolo: sigue
    /// pendiente y queda como píldora en el nav.
    pub dismissed: bool,
    /// Hay una llamada de la lista en curso (desemparejar, renombrar, desemparejar todos).
    pub list_busy: bool,
    /// Sube con cada PIN rechazado; la vista lo usa para reiniciar la sacudida.
    pub shake: u64,
    /// What the library list has selected (the request while one is up: see
    /// [`Self::selection`]).
    sel: PairSel,
    /// Ficha del destello de éxito activo, si hay.
    success: Option<u64>,
    flash_seq: u64,
}

impl PairingModel {
    /// Escena mientras hay un pedido sin cerrar y conexión, o mientras se ve el éxito.
    pub fn mode(&self) -> Mode {
        let asking = self.pending && !self.dismissed;
        if self.connected && (asking || self.success.is_some()) {
            Mode::Stage
        } else {
            Mode::Reposo
        }
    }

    /// Pedido cerrado localmente que sigue pendiente: la píldora "1 request".
    pub fn has_waiting_request(&self) -> bool {
        self.connected && self.pending && self.dismissed
    }

    /// Las animaciones (faro, pulso de la píldora, cursor) corren solo mientras hay un
    /// pedido a la vista (escena o píldora) y la ventana está activa. En reposo sin
    /// pedido, o con la ventana detrás de otra (un juego en streaming), todo queda quieto
    /// para no redibujar.
    pub fn should_animate(&self, window_active: bool) -> bool {
        window_active && (self.mode() == Mode::Stage || self.has_waiting_request())
    }

    /// Llegó un pedido (evento `pairing.pin_required` o `pairing.pending` al conectar).
    /// Abre la escena aunque antes se hubiera cerrado. Mientras se envía un PIN se
    /// ignora (el resultado del envío decide), y devuelve `false`.
    pub fn start_pending(&mut self) -> bool {
        if self.busy {
            return false;
        }
        self.pending = true;
        self.dismissed = false;
        self.success = None;
        self.message = None;
        // A request selects itself: its PIN shows in the detail.
        self.sel = PairSel::Request;
        true
    }

    /// "Not now" o Esc: cierra la escena. Durante el éxito, vuelve al reposo antes.
    pub fn dismiss(&mut self) {
        if self.success.take().is_some() {
            return;
        }
        if self.pending {
            self.dismissed = true;
            if matches!(self.message, Some(Message::Error(_))) {
                self.message = None;
            }
        }
    }

    /// La píldora del nav vuelve a abrir la escena.
    pub fn reopen(&mut self) {
        self.dismissed = false;
    }

    /// El botón Emparejar se habilita con PIN y nombre válidos, conectado y sin otra llamada.
    pub fn can_submit(&self, pin: &str, name: &str) -> bool {
        self.connected && !self.busy && pin_is_valid(pin) && name_is_valid(name)
    }

    /// Al completar el 4.º dígito se envía solo, con las mismas condiciones del botón.
    pub fn should_auto_submit(&self, pin: &str, name: &str) -> bool {
        self.can_submit(pin, name)
    }

    pub fn begin_submit(&mut self) {
        self.busy = true;
        self.message = None;
    }

    /// Resultado de `pairing.submit_pin`. Si salió bien devuelve la ficha del destello
    /// de éxito, para vencerlo con [`Self::expire_success`] tras [`SUCCESS_FLASH`].
    pub fn on_submit_result(&mut self, result: &Result<Value, ErrorBody>) -> Option<u64> {
        self.busy = false;
        match result {
            Ok(_) => {
                self.pending = false;
                self.dismissed = false;
                self.message = Some(Message::Ok(PAIRED_OK));
                self.flash_seq += 1;
                self.success = Some(self.flash_seq);
                self.success
            }
            Err(e) => {
                if e.code == "no_pending_pairing" {
                    self.pending = false;
                }
                self.shake += 1;
                self.message = Some(Message::Error(error_text(&e.code)));
                None
            }
        }
    }

    pub fn is_success(&self) -> bool {
        self.success.is_some()
    }

    /// Vence el destello si sigue siendo el de `token`. Devuelve si cambió algo.
    pub fn expire_success(&mut self, token: u64) -> bool {
        if self.success == Some(token) {
            self.success = None;
            true
        } else {
            false
        }
    }

    /// Se tecleó un dígito: el error anterior deja de valer.
    pub fn on_typing(&mut self) {
        if matches!(self.message, Some(Message::Error(_))) {
            self.message = None;
        }
    }

    pub fn stage_line(&self, pin_complete: bool, name_valid: bool) -> StageLine {
        if self.busy {
            return StageLine::Busy(STAGE_BUSY);
        }
        if let Some(Message::Error(text)) = self.message {
            return StageLine::Alert(text);
        }
        if pin_complete && !name_valid {
            return StageLine::Alert(NAME_NEEDED);
        }
        StageLine::Hint(STAGE_HINT)
    }

    /// Empieza una llamada de la lista. No si hay otra llamada en curso. Limpia un error
    /// viejo pero deja un aviso de éxito reciente.
    /// Whether a list call (rename, unpair) can start now.
    pub fn can_list_call(&self) -> bool {
        !self.busy && !self.list_busy
    }

    pub fn begin_list_call(&mut self) -> bool {
        if self.busy || self.list_busy {
            return false;
        }
        self.list_busy = true;
        if matches!(self.message, Some(Message::Error(_))) {
            self.message = None;
        }
        true
    }

    pub fn on_list_result(&mut self, result: &Result<Value, ErrorBody>) {
        self.list_busy = false;
        if let Err(e) = result {
            self.message = Some(Message::Error(error_text(&e.code)));
        }
    }

    /// A request is up (waiting for its PIN or closed with "Not now"): the PENDING group,
    /// the nav count and the strip button.
    pub fn has_request(&self) -> bool {
        self.connected && self.pending
    }

    fn device_ids(&self) -> Vec<&str> {
        self.clients.iter().map(|c| c.uuid.as_str()).collect()
    }

    /// What the detail shows: the request while it asks for the PIN (or flashes its success),
    /// else the list's selection, or this PC once that is gone.
    pub fn selection(&self) -> PairSel {
        if self.mode() == Mode::Stage {
            return PairSel::Request;
        }
        let sel = pair_resolve(&self.sel, self.has_request(), &self.device_ids());
        // A request closed with "Not now" stays listed but isn't selected.
        if sel == PairSel::Request {
            PairSel::Host
        } else {
            sel
        }
    }

    /// Selects a row. The request opens its PIN again; anything else closes a request that was
    /// asking (it stays pending under PENDING) or ends the success flash.
    pub fn select(&mut self, sel: PairSel) {
        match sel {
            PairSel::Request if self.has_request() => {
                self.reopen();
                self.sel = PairSel::Request;
            }
            PairSel::Request => {}
            other => {
                if self.mode() == Mode::Stage {
                    self.dismiss();
                }
                self.sel = other;
            }
        }
    }

    /// The devices the list shows for `filter` (already trimmed and lowercased).
    pub fn shown_clients(&self, filter: &str) -> Vec<&Client> {
        self.clients
            .iter()
            .filter(|c| filter.is_empty() || c.name.to_lowercase().contains(filter))
            .collect()
    }

    /// The row the arrows land on from the current selection, among the rows on screen: the
    /// filter applied and the `collapsed` groups (`pc`, `pend`, `paired`) left out. While the
    /// request asks for its PIN the arrows stay put: moving off it would close it.
    pub fn step(&self, mv: Move, filter: &str, collapsed: &[&str]) -> Option<PairSel> {
        if self.mode() == Mode::Stage {
            return None;
        }
        let open = |g: &str| !collapsed.contains(&g);
        let devices: Vec<&str> = if open("paired") {
            self.shown_clients(filter).iter().map(|c| c.uuid.as_str()).collect()
        } else {
            Vec::new()
        };
        let mut rows = pair_rows(open("pend") && self.has_request(), &devices);
        if !open("pc") {
            rows.retain(|r| *r != PairSel::Host);
        }
        step_in(&rows, &self.selection(), mv)
    }

    /// Al perder la conexión no hay pedido pendiente ni llamada que esperar; la lista
    /// queda (atenuada en la vista) hasta que se pueda volver a pedir.
    pub fn set_connected(&mut self, connected: bool) {
        self.connected = connected;
        if !connected {
            self.pending = false;
            self.dismissed = false;
            self.busy = false;
            self.list_busy = false;
            self.success = None;
        }
    }
}

/// Las cuatro casillas del PIN y cuál está activa.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct PinEntry {
    pub digits: [Option<char>; PIN_LEN],
    pub active: usize,
}

impl PinEntry {
    /// Un dígito ASCII va a la casilla activa y avanza; lo demás se ignora. Devuelve si
    /// con este dígito el PIN quedó completo (para el autoenvío).
    pub fn push(&mut self, c: char) -> bool {
        if !c.is_ascii_digit() {
            return false;
        }
        self.digits[self.active] = Some(c);
        if self.active + 1 < PIN_LEN {
            self.active += 1;
        }
        self.is_complete()
    }

    /// Texto tecleado, dígito por dígito. Devuelve si el PIN quedó completo con él.
    pub fn type_text(&mut self, text: &str) -> bool {
        let mut complete = false;
        for c in text.chars() {
            complete = self.push(c) || complete;
        }
        complete
    }

    pub fn is_complete(&self) -> bool {
        self.digits.iter().all(Option::is_some)
    }

    /// Borra la casilla activa; si ya estaba vacía, vuelve a la anterior y la borra.
    pub fn backspace(&mut self) {
        if self.digits[self.active].is_none() && self.active > 0 {
            self.active -= 1;
        }
        self.digits[self.active] = None;
    }

    /// Pegar exactamente 4 dígitos ASCII (con espacios alrededor) llena todas las casillas.
    pub fn paste(&mut self, text: &str) {
        let text = text.trim();
        if pin_is_valid(text) {
            for (slot, c) in self.digits.iter_mut().zip(text.chars()) {
                *slot = Some(c);
            }
            self.active = PIN_LEN - 1;
        }
    }

    pub fn clear(&mut self) {
        *self = PinEntry::default();
    }

    pub fn set_active(&mut self, i: usize) {
        self.active = i.min(PIN_LEN - 1);
    }

    pub fn move_left(&mut self) {
        self.active = self.active.saturating_sub(1);
    }

    pub fn move_right(&mut self) {
        self.set_active(self.active + 1);
    }

    /// Los dígitos cargados, en orden (vale como PIN solo si son los cuatro).
    pub fn value(&self) -> String {
        self.digits.iter().flatten().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cluehost_proto::ErrorBody;
    use serde_json::json;

    #[test]
    fn pin_validation() {
        assert!(pin_is_valid("0123"));
        for p in ["", "123", "12345", "12a4", "١٢٣٤"] {
            assert!(!pin_is_valid(p));
        }
    }

    #[test]
    fn name_validation() {
        assert!(name_is_valid("Tablet"));
        assert!(!name_is_valid("   "));
        assert!(!name_is_valid(&"x".repeat(65)));
        assert!(name_is_valid(&"x".repeat(64)));
        assert!(name_is_valid(&format!("  {}  ", "ñ".repeat(64))));
    }

    #[test]
    fn error_text_for_no_pending() {
        assert_eq!(
            error_text("no_pending_pairing"),
            "There's no pairing request. Start pairing from your tablet."
        );
    }

    #[test]
    fn error_text_fallback() {
        assert_eq!(
            error_text("whatever"),
            "Something went wrong. Check the ClueHost log."
        );
    }

    #[test]
    fn error_text_table() {
        assert_eq!(
            error_text("pin_rejected"),
            "That PIN doesn't match. Check it on your tablet."
        );
        assert_eq!(
            error_text("invalid_args"),
            "Check the PIN (4 digits) and the name."
        );
        assert_eq!(error_text("disconnected"), "Couldn't reach ClueHost.");
        assert_eq!(error_text("timeout"), "Couldn't reach ClueHost.");
    }

    #[test]
    fn pin_entry_typing_advances_and_ignores_non_digits() {
        let mut p = PinEntry::default();
        p.type_text("1");
        p.type_text("a");
        p.type_text("٢");
        p.type_text("2");
        assert_eq!(p.active, 2);
        p.type_text("3");
        p.type_text("4");
        assert_eq!(p.value(), "1234");
        assert_eq!(p.active, 3);
        // En la última casilla, otro dígito la reemplaza.
        p.type_text("9");
        assert_eq!(p.value(), "1239");
    }

    #[test]
    fn pin_entry_backspace_goes_back() {
        let mut p = PinEntry::default();
        p.type_text("1");
        p.type_text("2");
        assert_eq!(p.active, 2);
        p.backspace(); // casilla 2 vacía: vuelve a la 1 y la borra
        assert_eq!(p.active, 1);
        assert_eq!(p.value(), "1");
        p.backspace();
        assert_eq!(p.active, 0);
        assert_eq!(p.value(), "");
        p.backspace(); // sin efecto en la primera vacía
        assert_eq!(p.active, 0);

        let mut full = PinEntry::default();
        full.paste("5678");
        full.backspace(); // la última tiene dígito: lo borra y se queda
        assert_eq!(full.active, 3);
        assert_eq!(full.value(), "567");
    }

    #[test]
    fn pin_entry_paste_fills_all() {
        let mut p = PinEntry::default();
        p.type_text("9");
        p.paste(" 0123\r\n");
        assert_eq!(p.value(), "0123");
        assert_eq!(p.active, 3);
        for bad in ["123", "12345", "12a4", "١٢٣٤"] {
            let mut q = PinEntry::default();
            q.paste(bad);
            assert_eq!(q.value(), "", "{bad:?}");
        }
        p.clear();
        assert_eq!(p.value(), "");
        assert_eq!(p.active, 0);
    }

    #[test]
    fn can_submit_needs_valid_input_connection_and_idle() {
        let mut m = PairingModel {
            connected: true,
            ..Default::default()
        };
        assert!(m.can_submit("1234", "Tablet"));
        assert!(!m.can_submit("123", "Tablet"));
        assert!(!m.can_submit("1234", " "));
        m.busy = true;
        assert!(!m.can_submit("1234", "Tablet"));
        m.busy = false;
        m.connected = false;
        assert!(!m.can_submit("1234", "Tablet"));
    }

    #[test]
    fn parses_pending_and_clients() {
        assert_eq!(parse_pending(&json!({"pending": true})), Some(true));
        assert_eq!(parse_pending(&json!({})), None);
        let clients = parse_clients(&json!({"clients": [
            {"uuid": "a", "name": "Tablet", "connected": true},
            {"uuid": "b", "name": "Tele", "connected": false}
        ]}))
        .unwrap();
        assert_eq!(clients.len(), 2);
        assert_eq!(clients[0].name, "Tablet");
        assert!(clients[0].connected);
        assert_eq!(parse_clients(&json!({"nope": 1})), None);
    }

    #[test]
    fn submit_results() {
        let mut m = PairingModel {
            connected: true,
            pending: true,
            busy: true,
            ..Default::default()
        };
        m.on_submit_result(&Ok(json!({})));
        assert!(!m.busy);
        assert!(!m.pending);
        assert_eq!(m.message, Some(Message::Ok("Done, device paired.")));

        m.busy = true;
        m.pending = true;
        m.on_submit_result(&Err(ErrorBody {
            code: "pin_rejected".into(),
            message: "x".into(),
        }));
        assert!(!m.busy);
        assert!(m.pending, "un PIN rechazado no cierra el pedido");
        assert_eq!(
            m.message,
            Some(Message::Error(
                "That PIN doesn't match. Check it on your tablet."
            ))
        );

        m.on_submit_result(&Err(ErrorBody {
            code: "no_pending_pairing".into(),
            message: "x".into(),
        }));
        assert!(!m.pending, "el host dice que no hay pedido");
    }

    #[test]
    fn disconnect_clears_pending_and_keeps_list() {
        let mut m = PairingModel {
            connected: true,
            pending: true,
            busy: true,
            clients: vec![cluehost_proto::Client {
                uuid: "a".into(),
                name: "Tablet".into(),
                connected: true,
            }],
            message: None,
            ..Default::default()
        };
        m.set_connected(false);
        assert!(!m.connected);
        assert!(!m.pending);
        assert!(!m.busy);
        assert_eq!(m.clients.len(), 1);
        m.set_connected(true);
        assert!(m.connected);
    }

    fn connected() -> PairingModel {
        PairingModel {
            connected: true,
            ..Default::default()
        }
    }

    fn err(code: &str) -> Result<serde_json::Value, ErrorBody> {
        Err(ErrorBody {
            code: code.into(),
            message: "x".into(),
        })
    }

    #[test]
    fn mode_is_stage_only_when_pending_not_dismissed_and_connected() {
        let mut m = connected();
        assert_eq!(m.mode(), Mode::Reposo);
        assert!(m.start_pending());
        assert_eq!(m.mode(), Mode::Stage);
        m.dismiss();
        assert_eq!(m.mode(), Mode::Reposo);
        m.reopen();
        assert_eq!(m.mode(), Mode::Stage);
        m.set_connected(false);
        assert_eq!(m.mode(), Mode::Reposo);
    }

    #[test]
    fn dismissed_request_stays_as_a_waiting_request() {
        let mut m = connected();
        assert!(!m.has_waiting_request());
        m.start_pending();
        assert!(!m.has_waiting_request(), "en escena no hay píldora");
        m.dismiss();
        assert!(m.pending, "no hay rechazo: el pedido sigue pendiente");
        assert!(m.has_waiting_request());
        m.reopen();
        assert!(!m.has_waiting_request());
    }

    #[test]
    fn dismiss_clears_a_stage_error() {
        let mut m = connected();
        m.start_pending();
        m.begin_submit();
        m.on_submit_result(&err("pin_rejected"));
        m.dismiss();
        assert_eq!(m.message, None);
    }

    #[test]
    fn new_pin_required_clears_a_previous_dismissal() {
        let mut m = connected();
        m.start_pending();
        m.dismiss();
        assert!(m.start_pending());
        assert!(!m.dismissed);
        assert_eq!(m.mode(), Mode::Stage);
    }

    #[test]
    fn pin_required_is_ignored_while_a_submit_is_in_flight() {
        let mut m = connected();
        m.start_pending();
        m.begin_submit();
        m.message = None;
        assert!(!m.start_pending());
        assert!(m.busy, "la llamada sigue en curso");
    }

    #[test]
    fn push_reports_when_the_pin_becomes_complete() {
        let mut p = PinEntry::default();
        assert!(!p.push('1'));
        assert!(!p.push('x'), "lo que no es dígito no cuenta");
        assert!(!p.push('2'));
        assert!(!p.push('3'));
        assert!(p.push('4'));
        assert!(p.is_complete());
        assert_eq!(p.value(), "1234");
    }

    #[test]
    fn auto_submit_needs_complete_pin_valid_name_and_idle() {
        let mut m = connected();
        m.start_pending();
        assert!(m.should_auto_submit("1234", "Tablet"));
        assert!(!m.should_auto_submit("123", "Tablet"));
        assert!(!m.should_auto_submit("1234", "  "));
        m.begin_submit();
        assert!(!m.should_auto_submit("1234", "Tablet"));
    }

    #[test]
    fn success_flashes_on_stage_then_expires_to_reposo() {
        let mut m = connected();
        m.start_pending();
        m.begin_submit();
        let token = m.on_submit_result(&Ok(json!({}))).expect("flash token");
        assert!(!m.pending);
        assert!(m.is_success());
        assert_eq!(m.mode(), Mode::Stage, "el éxito se ve en la escena");
        assert!(m.expire_success(token));
        assert!(!m.is_success());
        assert_eq!(m.mode(), Mode::Reposo);
        assert_eq!(
            m.message,
            Some(Message::Ok(PAIRED_OK)),
            "el aviso queda en reposo"
        );
    }

    #[test]
    fn a_stale_flash_timer_does_not_cut_a_newer_flash() {
        let mut m = connected();
        m.start_pending();
        m.begin_submit();
        let old = m.on_submit_result(&Ok(json!({}))).unwrap();
        m.start_pending();
        m.begin_submit();
        let new = m.on_submit_result(&Ok(json!({}))).unwrap();
        assert!(!m.expire_success(old));
        assert!(m.is_success());
        assert!(m.expire_success(new));
    }

    #[test]
    fn dismiss_during_success_returns_to_reposo() {
        let mut m = connected();
        m.start_pending();
        m.begin_submit();
        m.on_submit_result(&Ok(json!({})));
        m.dismiss();
        assert!(!m.is_success());
        assert_eq!(m.mode(), Mode::Reposo);
    }

    #[test]
    fn each_submit_error_bumps_the_shake_and_typing_clears_it() {
        let mut m = connected();
        m.start_pending();
        let before = m.shake;
        m.begin_submit();
        m.on_submit_result(&err("pin_rejected"));
        assert_eq!(m.shake, before + 1);
        m.begin_submit();
        m.on_submit_result(&err("pin_rejected"));
        assert_eq!(m.shake, before + 2);
        m.on_typing();
        assert_eq!(m.message, None);
        // Escribir no borra un aviso de éxito.
        m.message = Some(Message::Ok(PAIRED_OK));
        m.on_typing();
        assert_eq!(m.message, Some(Message::Ok(PAIRED_OK)));
    }

    #[test]
    fn stage_line_texts() {
        let mut m = connected();
        m.start_pending();
        assert_eq!(m.stage_line(false, true), StageLine::Hint(STAGE_HINT));
        assert_eq!(m.stage_line(true, false), StageLine::Alert(NAME_NEEDED));
        m.begin_submit();
        assert_eq!(m.stage_line(true, true), StageLine::Busy(STAGE_BUSY));
        m.on_submit_result(&err("pin_rejected"));
        assert_eq!(
            m.stage_line(false, true),
            StageLine::Alert("That PIN doesn't match. Check it on your tablet.")
        );
    }

    #[test]
    fn list_calls_respect_busy() {
        let mut m = connected();
        m.busy = true;
        assert!(!m.can_list_call());
        assert!(!m.begin_list_call(), "no mientras se envía el PIN");
        m.busy = false;
        assert!(m.can_list_call());
        assert!(m.begin_list_call());
        assert!(m.list_busy);
        assert!(!m.can_list_call(), "la confirmación se atenúa");
        assert!(!m.begin_list_call(), "una a la vez");
        m.on_list_result(&Ok(json!({})));
        assert!(!m.list_busy);
        assert!(m.begin_list_call());
    }

    #[test]
    fn list_calls_keep_a_fresh_success_message() {
        let mut m = connected();
        m.message = Some(Message::Ok(PAIRED_OK));
        assert!(m.begin_list_call());
        assert_eq!(m.message, Some(Message::Ok(PAIRED_OK)));
        m.on_list_result(&Ok(json!({})));
        assert_eq!(m.message, Some(Message::Ok(PAIRED_OK)));

        // Un error viejo sí se limpia, y uno nuevo se muestra.
        m.message = Some(Message::Error("viejo"));
        assert!(m.begin_list_call());
        assert_eq!(m.message, None);
        m.on_list_result(&err("not_found"));
        assert_eq!(
            m.message,
            Some(Message::Error(
                "Something went wrong. Check the ClueHost log."
            ))
        );
    }

    #[test]
    fn rename_commit_needs_a_valid_name() {
        assert!(rename_can_commit("Tele"));
        assert!(!rename_can_commit("   "));
        assert!(!rename_can_commit(&"x".repeat(65)));
    }

    #[test]
    fn unpair_confirmation_names_the_device() {
        assert_eq!(unpair_confirm("Pixel Tab"), "Unpair Pixel Tab?");
    }

    #[test]
    fn unpair_all_confirmation_counts_devices() {
        assert_eq!(unpair_all_body(1), "This device will need a new PIN to pair again.");
        assert_eq!(unpair_all_body(3), "All 3 devices will need a new PIN to pair again.");
    }

    #[test]
    fn disconnect_ends_flash_and_list_call() {
        let mut m = connected();
        m.start_pending();
        m.begin_submit();
        m.on_submit_result(&Ok(json!({})));
        m.begin_list_call();
        m.set_connected(false);
        assert!(!m.is_success());
        assert!(!m.list_busy);
    }

    #[test]
    fn animates_only_for_a_request_in_an_active_window() {
        let mut m = connected();
        assert!(!m.should_animate(true), "reposo sin pedido: todo quieto");
        m.start_pending();
        assert!(m.should_animate(true), "escena con la ventana activa");
        assert!(!m.should_animate(false), "ventana inactiva: cuadro quieto");
        m.dismiss();
        assert!(m.should_animate(true), "pedido esperando en el nav");
        assert!(!m.should_animate(false));
        m.set_connected(false);
        assert!(!m.should_animate(true), "sin conexión: quieto");
    }

    fn device(uuid: &str, connected: bool) -> cluehost_proto::Client {
        cluehost_proto::Client {
            uuid: uuid.into(),
            name: format!("Device {uuid}"),
            connected,
        }
    }

    fn connected_with(devices: &[&str]) -> PairingModel {
        let mut m = PairingModel::default();
        m.set_connected(true);
        m.clients = devices.iter().map(|d| device(d, false)).collect();
        m
    }

    #[test]
    fn a_request_selects_itself() {
        let mut m = connected_with(&["a"]);
        m.select(PairSel::Device("a".into()));
        assert_eq!(m.selection(), PairSel::Device("a".into()));
        assert!(m.start_pending());
        assert_eq!(m.selection(), PairSel::Request);
        assert!(m.has_request());
    }

    #[test]
    fn selecting_another_row_closes_the_request_but_keeps_it_listed() {
        let mut m = connected_with(&["a"]);
        m.start_pending();
        m.select(PairSel::Device("a".into()));
        assert_eq!(m.selection(), PairSel::Device("a".into()));
        assert!(m.has_waiting_request(), "it waits under PENDING");
        assert_eq!(m.mode(), Mode::Reposo);
        // Selecting it again asks for the PIN again.
        m.select(PairSel::Request);
        assert_eq!(m.mode(), Mode::Stage);
        assert_eq!(m.selection(), PairSel::Request);
    }

    #[test]
    fn not_now_falls_back_to_this_pc() {
        let mut m = connected_with(&[]);
        m.start_pending();
        m.dismiss();
        assert_eq!(m.selection(), PairSel::Host);
        // Without a request the request row can't be selected.
        let mut idle = connected_with(&[]);
        idle.select(PairSel::Request);
        assert_eq!(idle.selection(), PairSel::Host);
    }

    #[test]
    fn an_unpaired_device_falls_back_to_this_pc() {
        let mut m = connected_with(&["a", "b"]);
        m.select(PairSel::Device("b".into()));
        m.clients.retain(|c| c.uuid != "b");
        assert_eq!(m.selection(), PairSel::Host);
    }

    #[test]
    fn after_the_success_flash_the_selection_returns_to_this_pc() {
        let mut m = connected_with(&[]);
        m.start_pending();
        m.begin_submit();
        let token = m.on_submit_result(&Ok(json!({}))).expect("a flash");
        assert_eq!(m.selection(), PairSel::Request, "the success shows in the detail");
        assert!(m.expire_success(token));
        assert_eq!(m.selection(), PairSel::Host);
    }

    #[test]
    fn arrows_move_through_pc_request_and_devices() {
        let mut m = connected_with(&["a", "b"]);
        assert_eq!(m.step(Move::Next, "", &[]), Some(PairSel::Device("a".into())));
        m.start_pending();
        m.dismiss();
        assert_eq!(m.step(Move::Next, "", &[]), Some(PairSel::Request));
        assert_eq!(m.step(Move::Last, "", &[]), Some(PairSel::Device("b".into())));
        m.select(PairSel::Device("b".into()));
        assert_eq!(m.step(Move::Prev, "", &[]), Some(PairSel::Device("a".into())));
        assert_eq!(m.step(Move::First, "", &[]), Some(PairSel::Host));
    }

    #[test]
    fn arrows_skip_rows_the_filter_or_a_collapsed_group_hides() {
        let mut m = connected_with(&["a", "b", "c"]);
        m.clients[1].name = "Living TV".into();
        // "Device a" and "Device c" match; b is hidden.
        assert_eq!(m.step(Move::Next, "device", &[]), Some(PairSel::Device("a".into())));
        m.select(PairSel::Device("a".into()));
        assert_eq!(m.step(Move::Next, "device", &[]), Some(PairSel::Device("c".into())));
        assert_eq!(m.shown_clients("living").len(), 1);
        // PAIRED collapsed: only this PC is left.
        assert_eq!(m.step(Move::Last, "", &["paired"]), Some(PairSel::Host));
        // THIS PC collapsed: First lands on the first device.
        assert_eq!(m.step(Move::First, "", &["pc"]), Some(PairSel::Device("a".into())));
    }

    #[test]
    fn arrows_do_not_close_a_request_asking_for_its_pin() {
        let mut m = connected_with(&["a"]);
        m.start_pending();
        assert_eq!(m.step(Move::Next, "", &[]), None);
        assert_eq!(m.step(Move::Last, "", &[]), None);
        assert_eq!(m.mode(), Mode::Stage, "the request is still asking");
    }
}
