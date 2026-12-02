//! Lógica pura de la sección Emparejar: validación, textos y transiciones de estado.

use cluehost_proto::{Client, ErrorBody};
use serde_json::Value;

/// Cantidad de casillas del PIN.
pub const PIN_LEN: usize = 4;
/// Largo máximo del nombre del dispositivo, en caracteres, tras `trim`.
pub const NAME_MAX: usize = 64;

pub const TITLE: &str = "Emparejar";
pub const PENDING_BANNER: &str =
    "Un dispositivo quiere emparejarse. Ingresá el PIN que muestra la tablet.";
pub const PIN_LABEL: &str = "PIN";
pub const NAME_LABEL: &str = "Nombre del dispositivo";
pub const NAME_DEFAULT: &str = "Tablet";
pub const PAIR_BUTTON: &str = "Emparejar";
pub const PAIRED_OK: &str = "Listo, dispositivo emparejado.";
pub const EMPTY_LIST: &str = "Todavía no hay dispositivos emparejados.";
pub const CONNECTED_BADGE: &str = "Conectado";
pub const UNPAIR: &str = "Desemparejar";
pub const UNPAIR_ALL: &str = "Desemparejar todos";
pub const UNPAIR_ALL_CONFIRM: &str =
    "¿Desemparejar todos los dispositivos? Van a tener que volver a emparejarse.";

/// Exactamente 4 dígitos ASCII (otros dígitos Unicode no valen).
pub fn pin_is_valid(pin: &str) -> bool {
    pin.len() == PIN_LEN && pin.bytes().all(|b| b.is_ascii_digit())
}

/// Entre 1 y 64 caracteres después de `trim`.
pub fn name_is_valid(name: &str) -> bool {
    (1..=NAME_MAX).contains(&name.trim().chars().count())
}

/// Texto para el usuario de un código de error del host o del transporte.
pub fn error_text(code: &str) -> &'static str {
    match code {
        "no_pending_pairing" => {
            "No hay ningún dispositivo esperando. Iniciá el emparejamiento desde la tablet."
        }
        "pin_rejected" => "El PIN no coincide. Probá de nuevo desde la tablet.",
        "invalid_args" => "Revisá el PIN (4 números) y el nombre.",
        "disconnected" | "timeout" => "No se pudo hablar con ClueHost.",
        _ => "Algo salió mal. Mirá el log de ClueHost.",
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
}

impl PairingModel {
    /// El botón Emparejar se habilita con PIN y nombre válidos, conectado y sin otra llamada.
    pub fn can_submit(&self, pin: &str, name: &str) -> bool {
        self.connected && !self.busy && pin_is_valid(pin) && name_is_valid(name)
    }

    /// Al perder la conexión no hay pedido pendiente ni llamada que esperar; la lista
    /// queda (atenuada en la vista) hasta que se pueda volver a pedir.
    pub fn set_connected(&mut self, connected: bool) {
        self.connected = connected;
        if !connected {
            self.pending = false;
            self.busy = false;
        }
    }

    pub fn on_submit_result(&mut self, result: &Result<Value, ErrorBody>) {
        self.busy = false;
        match result {
            Ok(_) => {
                self.pending = false;
                self.message = Some(Message::Ok(PAIRED_OK));
            }
            Err(e) => {
                if e.code == "no_pending_pairing" {
                    self.pending = false;
                }
                self.message = Some(Message::Error(error_text(&e.code)));
            }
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
    /// Texto tecleado: cada dígito ASCII va a la casilla activa y avanza; lo demás se ignora.
    pub fn type_text(&mut self, text: &str) {
        for c in text.chars().filter(char::is_ascii_digit) {
            self.digits[self.active] = Some(c);
            if self.active + 1 < PIN_LEN {
                self.active += 1;
            }
        }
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
            "No hay ningún dispositivo esperando. Iniciá el emparejamiento desde la tablet."
        );
    }

    #[test]
    fn error_text_fallback() {
        assert_eq!(
            error_text("whatever"),
            "Algo salió mal. Mirá el log de ClueHost."
        );
    }

    #[test]
    fn error_text_table() {
        assert_eq!(
            error_text("pin_rejected"),
            "El PIN no coincide. Probá de nuevo desde la tablet."
        );
        assert_eq!(
            error_text("invalid_args"),
            "Revisá el PIN (4 números) y el nombre."
        );
        assert_eq!(
            error_text("disconnected"),
            "No se pudo hablar con ClueHost."
        );
        assert_eq!(error_text("timeout"), "No se pudo hablar con ClueHost.");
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
        assert_eq!(
            m.message,
            Some(Message::Ok("Listo, dispositivo emparejado."))
        );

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
                "El PIN no coincide. Probá de nuevo desde la tablet."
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
        };
        m.set_connected(false);
        assert!(!m.connected);
        assert!(!m.pending);
        assert!(!m.busy);
        assert_eq!(m.clients.len(), 1);
        m.set_connected(true);
        assert!(m.connected);
    }
}
