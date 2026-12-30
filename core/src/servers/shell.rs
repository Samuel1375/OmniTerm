//! Terminal local entregue a quem entrou por SSH ou Telnet. Roda com o usuário que abriu o OmniTerm.
use crate::{local, session::*, Res};
use std::sync::Arc;
use tokio::sync::mpsc::{channel, Receiver};

#[derive(Clone)]
pub struct Keys(Arc<Sessions>, u64);
impl Keys {
    pub fn data(&self, d: Vec<u8>) { let _ = self.0.send(self.1, Input::Data(d)); }
    pub fn size(&self, c: u16, r: u16) { let _ = self.0.send(self.1, Input::Resize(c.clamp(2, 1000), r.clamp(2, 1000))); }
}
pub struct Shell { pub keys: Keys, out: Receiver<Event> }
impl Shell {
    pub fn open(shell: &str, (cols, rows): (u16, u16)) -> Res<Shell> {
        let s = Arc::new(Sessions::default());
        let (id, rx, done) = s.open();
        let (tx, out) = channel(64); // cliente lento segura a saída, em vez de encher a memória
        local::start(shell, cols.clamp(2, 1000), rows.clamp(2, 1000), rx, Arc::new(move |e| { let _ = tx.blocking_send(e); }), done)?;
        Ok(Shell { keys: Keys(s, id), out })
    }
    /// `None` quando o terminal termina.
    pub async fn read(&mut self) -> Option<Vec<u8>> {
        loop { match self.out.recv().await { Some(Event::Output(d)) => return Some(d), None | Some(Event::State(State::Exit { .. })) => return None, _ => {} } }
    }
}
impl Drop for Shell { fn drop(&mut self) { let _ = self.keys.0.send(self.keys.1, Input::Close); } }
