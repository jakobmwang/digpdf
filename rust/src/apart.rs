//! The reading's calls apart from it, in processes digpdf starts of itself: a page drawn for the reading in a process
//! that draws for it (drawn, references), and a document's pages read side by side (spread), as many at once as there
//! is room for (room). What crosses between the processes is written as bytes and read back (Wire). It is the same on
//! Linux, macOS and Windows: a process is started anew from the program, not copied.
use crate::maps::IndexMap;
use crate::page::drawn_page;
use crate::paint::{Box4, Colour4};
use crate::pdfium::{self, Document, Page};
use crate::render::{glyphs_shown, rules_shown, scan_ink, scan_strokes, Judged};
use crate::shapes::{draw_references, glyphs_unlike, AskKey, RefKey};
use std::hash::Hash;
use std::io::{Read, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, ExitStatus, Stdio};
use std::rc::Rc;

/// The environment variable that tells a process digpdf started of itself what it is for (serve_if_asked).
const ROLE: &str = "DIGPDF_ROLE";

/// What a page is drawn for, with what the drawing needs that the page does not hold: the calls made in a copy of
/// the process.
#[derive(Clone)]
pub enum Ask {
    /// glyphs_unlike, with the text page read anew
    Unlike(IndexMap<AskKey, (String, Vec<i64>)>),
    /// glyphs_shown
    Shown(Vec<Judged>),
    /// rules_shown
    Rules(Vec<((f64, f64, f64), Box4, Vec<usize>)>),
    /// scan_ink: the scan's box, the words' boxes
    Ink(Box4, Vec<Box4>),
    /// scan_strokes: the page's glyph height
    Strokes(f64),
}

/// The call ask is for on page n of doc, as the reading has the page (drawn_page), its answer written as bytes.
fn answer(doc: &Document, n: usize, page: &Page, ask: &Ask) -> Vec<u8> {
    let mut out = vec![];
    match ask {
        Ask::Unlike(asked) => {
            let tp = crate::page::text_page(page).expect("the text page");
            glyphs_unlike(doc, n, page, &tp, asked).put(&mut out)
        }
        Ask::Shown(judged) => glyphs_shown(doc, n, page, judged).put(&mut out),
        Ask::Rules(asked) => rules_shown(doc, n, page, asked).put(&mut out),
        Ask::Ink(scan, boxes) => scan_ink(doc, n, page, *scan, boxes).put(&mut out),
        Ask::Strokes(h) => scan_strokes(doc, n, page, *h).put(&mut out),
    }
    out
}

/// A process digpdf started of itself, its stdin and stdout this process's to write to and read from.
struct Started {
    child: Child,
    to: ChildStdin,
    from: ChildStdout,
}

/// digpdf started anew for role (ROLE), with args. On Linux it ends with this process: a reading stopped from
/// outside leaves none of its processes running; elsewhere it ends when it finds its stdin closed.
fn started(role: &str, args: &[&std::ffi::OsStr]) -> std::io::Result<Started> {
    let mut c = Command::new(std::env::current_exe()?);
    c.args(args).env(ROLE, role).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit());
    #[cfg(target_os = "linux")]
    unsafe {
        use std::os::unix::process::CommandExt;
        c.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
            Ok(())
        });
    }
    let mut child = c.spawn()?;
    let (to, from) = (child.stdin.take().expect("its stdin"), child.stdout.take().expect("its stdout"));
    Ok(Started { child, to, from })
}

/// A message sent: its length, and its bytes.
pub(crate) fn send(to: &mut impl Write, msg: &[u8]) -> std::io::Result<()> {
    to.write_all(&(msg.len() as u64).to_le_bytes())?;
    to.write_all(msg)?;
    to.flush()
}

/// A message received (send), or None where the other end is closed.
pub(crate) fn receive(from: &mut impl Read) -> Option<Vec<u8>> {
    let mut len = [0u8; 8];
    from.read_exact(&mut len).ok()?;
    let mut msg = vec![0u8; u64::from_le_bytes(len) as usize];
    from.read_exact(&mut msg).ok()?;
    Some(msg)
}

/// What a failed call says: the panic's message.
fn what_failed(e: &Box<dyn std::any::Any + Send>) -> String {
    e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_else(|| "a panic".into())
}

/// The process that draws for this one's reading, and the bytes of the document it draws.
#[cfg(not(target_arch = "wasm32"))]
struct Drawer {
    process: Started,
    of: *const Vec<u8>,
}

#[cfg(not(target_arch = "wasm32"))]
impl Drop for Drawer {
    fn drop(&mut self) {
        let _ = self.process.child.kill();
        let _ = self.process.child.wait();
    }
}

#[cfg(not(target_arch = "wasm32"))]
thread_local! {
    static DRAWER: std::cell::RefCell<Option<Drawer>> = const { std::cell::RefCell::new(None) };
}

/// What page n of doc shows for ask (Ask), drawn apart from the reading. What pdfium draws leaves traces in its fonts:
/// a font pdfium stands in for one the file does not embed is fitted to each glyph it draws, and the glyph boxes read
/// after it come out wider - 0.4 pt on a word, in every document read after - so the page is drawn in another process,
/// and the reading goes on as if nothing had been drawn. digpdf starts that process of itself the first time the
/// reading asks, and hands it the bytes the document is read from; before each drawing, it sets pdfium up anew and
/// opens the document again, with page n as the reading has it (serve_drawings): each drawing is made as in a process
/// that has drawn nothing. A failure there fails the call (a panic), and the next call starts the process anew.
///
/// In WebAssembly, where no process is started, the drawing is made in another instance of the module, with a pdfium
/// of its own (web::draw), the same way (drawing).
pub fn drawn<T: Wire>(doc: &Document, n: usize, ask: Ask) -> T {
    let mut msg = vec![];
    n.put(&mut msg);
    doc.turns.borrow().get(&n).copied().flatten().put(&mut msg); // the page set straight as the reading has it
    doc.parts.borrow().get(&n).cloned().unwrap_or_default().put(&mut msg); // and its parts
    ask.put(&mut msg);
    #[cfg(target_arch = "wasm32")]
    let reply = Some(crate::web::draw(doc.data(), &msg));
    #[cfg(not(target_arch = "wasm32"))]
    let reply = drawn_apart(doc, &msg);
    let reply = reply.filter(|r| !r.is_empty());
    let Some(reply) = reply else { panic!("drawing the page failed:\nthe copy of the process ended without a result") };
    let mut rest = &reply[1..];
    if reply[0] == 0 {
        panic!("drawing the page failed:\n{}", String::get(&mut rest));
    }
    T::get(&mut rest)
}

/// drawn's message msg sent to the process that draws for this one's reading, started the first time and anew after
/// one that failed, and its reply; None where the process ended without one.
#[cfg(not(target_arch = "wasm32"))]
fn drawn_apart(doc: &Document, msg: &[u8]) -> Option<Vec<u8>> {
    let of = Rc::as_ptr(doc.data());
    DRAWER.with(|d| {
        let mut d = d.borrow_mut();
        if d.as_ref().is_some_and(|x| x.of != of) {
            *d = None;
        }
        if d.is_none() {
            *d = started("draw", &[]).ok().and_then(|mut process| {
                send(&mut process.to, doc.data()).ok()?;
                Some(Drawer { process, of })
            });
        }
        let x = d.as_mut()?;
        let got = send(&mut x.process.to, msg).ok().and_then(|_| receive(&mut x.process.from));
        if got.is_none() {
            *d = None;
        }
        got
    })
}

/// One drawing for drawn's message msg, on the document whose bytes are data: pdfium set up anew, the document opened
/// again, the page as the reading has it - with what its annotations draw drawn on it (drawn_page), or as it is where
/// that fails - and the answer (answer). A failure fails the call (a panic).
pub fn drawing(data: &Rc<Vec<u8>>, msg: &[u8]) -> Vec<u8> {
    let mut rest = msg;
    let n = usize::get(&mut rest);
    let turn = Option::<(f64, f64, f64)>::get(&mut rest);
    let parts = Vec::<crate::page::PartTurn>::get(&mut rest);
    let ask = Ask::get(&mut rest);
    pdfium::fresh();
    let doc = Document::open(data.clone()).expect("the document again");
    doc.turns.borrow_mut().insert(n, turn);
    doc.parts.borrow_mut().insert(n, parts);
    let page = match drawn_page(&doc, n) {
        Ok((page, _)) => page,
        Err(_) => doc.page(n).expect("the page again"),
    };
    answer(&doc, n, &page, &ask)
}

/// The process that draws (drawn): the document's bytes, then for each message a drawing (drawing), and its answer
/// or what failed. It ends where its stdin is closed.
fn serve_drawings() {
    let (mut input, mut output) = (std::io::stdin().lock(), std::io::stdout().lock());
    let Some(data) = receive(&mut input) else { return };
    let data = Rc::new(data);
    while let Some(msg) = receive(&mut input) {
        let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drawing(&data, &msg)));
        let mut out = vec![];
        match got {
            Ok(b) => {
                out.push(1u8);
                out.extend_from_slice(&b);
            }
            Err(e) => {
                out.push(0u8);
                what_failed(&e).put(&mut out);
            }
        }
        if send(&mut output, &out).is_err() {
            return;
        }
    }
}

/// draw_references in a process digpdf starts of itself, so the reading's pdfium draws nothing: where the shapes
/// packed in the program were drawn by another version of pdfium (shapes::packed_drawn).
pub fn references() -> IndexMap<RefKey, Vec<u8>> {
    let mut p = started("references", &[]).expect("a process to draw the reference shapes in");
    let got = receive(&mut p.from).expect("the reference shapes drawn");
    let _ = p.child.wait();
    <IndexMap<RefKey, Vec<u8>> as Wire>::get(&mut &got[..])
}

/// What a process digpdf started of itself is for (ROLE), done until it is done: drawing for a reading
/// (serve_drawings), drawing the reference shapes (references), reading a document's pages (print::serve_pages, the
/// file its first argument names) or the pieces of their lines (print::serve_pieces); the process then ends. A process started otherwise goes on as the program it is.
pub fn serve_if_asked() {
    let Ok(role) = std::env::var(ROLE) else { return };
    match role.as_str() {
        "draw" => serve_drawings(),
        "references" => {
            let mut out = vec![];
            draw_references().put(&mut out);
            let _ = send(&mut std::io::stdout().lock(), &out);
        }
        "pages" => crate::print::serve_pages(std::path::Path::new(&std::env::args_os().nth(1).unwrap_or_default())),
        "pieces" => crate::print::serve_pieces(std::path::Path::new(&std::env::args_os().nth(1).unwrap_or_default())),
        _ => std::process::exit(2),
    }
    std::process::exit(0);
}

/// How many processes side by side n calls have room for, at least one and at most n: the cores this process may run
/// on (its affinity and its CPU quota, as available_parallelism reads them), less those other processes keep busy as
/// it asks - on Linux, the running ones /proc/loadavg counts, itself not among them. A caller that runs several
/// readings side by side, each pinned to a core of its own or each keeping one busy, leaves no room, and the calls run
/// in this process as before; a reading run alone has every core that is free.
pub fn room(n: usize) -> usize {
    let allowed = std::thread::available_parallelism().map(|k| k.get()).unwrap_or(1);
    allowed.min(free_cores().unwrap_or(allowed)).min(n).max(1)
}

/// The cores no other process keeps busy, on Linux: the cores online less the running processes (/proc/loadavg's
/// fourth field, running/all), this one not among them.
fn free_cores() -> Option<usize> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let online = std::thread::available_parallelism().ok()?.get().max(cores_online()?);
    let running: usize = std::fs::read_to_string("/proc/loadavg").ok()?.split_whitespace().nth(3)?.split('/').next()?.parse().ok()?;
    Some(online.saturating_sub(running.saturating_sub(1)))
}

#[cfg(unix)]
fn cores_online() -> Option<usize> {
    let k = unsafe { libc::sysconf(libc::_SC_NPROCESSORS_ONLN) };
    (k > 0).then_some(k as usize)
}

#[cfg(not(unix))]
fn cores_online() -> Option<usize> {
    None
}

/// f(0), f(1), …, f(n - 1), in k processes side by side, their results handed back in that order. digpdf starts the
/// k processes of itself for role, with args (serve_if_asked), and each does what f does with the message ask(i)
/// gives call i: it takes the next call none has taken yet, so a slow call holds up only its own process, and hands
/// back its result as soon as it has it.
/// The calls must not depend on one another: each runs in whichever process takes it, after whichever calls that
/// process ran before. With room for one (k = 1), or where no process can be started, the calls run in this process,
/// one after the other.
///
/// A process that ends without handing back a call it took (killed, or crashed in a library) ends this process the way
/// it ended, as the call would have ended it where it ran in this process.
pub fn spread<T: Wire>(n: usize, k: usize, f: impl Fn(usize) -> T, ask: impl Fn(usize) -> Vec<u8>, role: &str, args: &[&std::ffi::OsStr]) -> Vec<T> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{mpsc, Arc};
    if k <= 1 || n <= 1 {
        return (0..n).map(f).collect();
    }
    let mut processes: Vec<Started> = vec![];
    for _ in 0..k.min(n) {
        match started(role, args) {
            Ok(p) => processes.push(p),
            Err(_) => break,
        }
    }
    if processes.is_empty() {
        return (0..n).map(f).collect();
    }
    // a thread for each process hands it the next call and brings back its result
    let asks: Arc<Vec<Vec<u8>>> = Arc::new((0..n).map(ask).collect());
    let next = Arc::new(AtomicUsize::new(0));
    let (tx, rx) = mpsc::channel::<(usize, Vec<u8>)>();
    let mut children = vec![];
    let mut threads = vec![];
    for p in processes {
        let Started { child, mut to, mut from } = p;
        children.push(child);
        let (next, tx, asks) = (next.clone(), tx.clone(), asks.clone());
        threads.push(std::thread::spawn(move || loop {
            let i = next.fetch_add(1, Ordering::SeqCst);
            if i >= n {
                break; // its stdin closed, the process ends
            }
            let Some(got) = send(&mut to, &asks[i]).ok().and_then(|_| receive(&mut from)) else { break };
            if tx.send((i, got)).is_err() {
                break;
            }
        }));
    }
    drop(tx);
    let mut got: Vec<Option<Vec<u8>>> = vec![None; n];
    for (i, r) in rx {
        got[i] = Some(r);
    }
    for t in threads {
        let _ = t.join();
    }
    let ended: Vec<ExitStatus> = children.iter_mut().filter_map(|c| c.wait().ok()).collect();
    if got.iter().any(|g| g.is_none()) {
        for status in &ended {
            end_as(status);
        }
        panic!("a process reading the pages ended without handing back what it took");
    }
    got.into_iter().map(|g| T::get(&mut &g.unwrap()[..])).collect()
}

/// This process ended the way another ended, where that one failed: by its signal, or with its exit code.
fn end_as(status: &ExitStatus) {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(sig) = status.signal() {
            unsafe {
                libc::signal(sig, libc::SIG_DFL);
                libc::kill(libc::getpid(), sig);
            }
        }
    }
    if let Some(code) = status.code().filter(|&c| c != 0) {
        std::process::exit(code);
    }
}

/// A value sent to another process: written as bytes, and read back.
pub trait Wire: Sized {
    fn put(&self, out: &mut Vec<u8>);
    fn get(input: &mut &[u8]) -> Self;
}

fn take<'a>(input: &mut &'a [u8], n: usize) -> &'a [u8] {
    let (a, b) = input.split_at(n);
    *input = b;
    a
}

macro_rules! wire_num {
    ($($t:ty),*) => {$(
        impl Wire for $t {
            fn put(&self, out: &mut Vec<u8>) { out.extend_from_slice(&self.to_le_bytes()) }
            fn get(input: &mut &[u8]) -> Self { <$t>::from_le_bytes(take(input, std::mem::size_of::<$t>()).try_into().unwrap()) }
        }
    )*};
}
wire_num!(u8, u32, i32, i64, u64, usize, f64, f32);

impl Wire for bool {
    fn put(&self, out: &mut Vec<u8>) {
        out.push(*self as u8)
    }
    fn get(input: &mut &[u8]) -> Self {
        take(input, 1)[0] != 0
    }
}

impl Wire for String {
    fn put(&self, out: &mut Vec<u8>) {
        self.len().put(out);
        out.extend_from_slice(self.as_bytes());
    }
    fn get(input: &mut &[u8]) -> Self {
        let n = usize::get(input);
        String::from_utf8(take(input, n).to_vec()).unwrap()
    }
}

impl<T: Wire> Wire for Option<T> {
    fn put(&self, out: &mut Vec<u8>) {
        match self {
            None => out.push(0),
            Some(v) => {
                out.push(1);
                v.put(out)
            }
        }
    }
    fn get(input: &mut &[u8]) -> Self {
        if take(input, 1)[0] == 0 { None } else { Some(T::get(input)) }
    }
}

impl<T: Wire> Wire for Vec<T> {
    fn put(&self, out: &mut Vec<u8>) {
        self.len().put(out);
        for v in self {
            v.put(out);
        }
    }
    fn get(input: &mut &[u8]) -> Self {
        let n = usize::get(input);
        (0..n).map(|_| T::get(input)).collect()
    }
}

impl<A: Wire, B: Wire> Wire for (A, B) {
    fn put(&self, out: &mut Vec<u8>) {
        self.0.put(out);
        self.1.put(out);
    }
    fn get(input: &mut &[u8]) -> Self {
        let a = A::get(input);
        (a, B::get(input))
    }
}

impl<A: Wire, B: Wire, C: Wire> Wire for (A, B, C) {
    fn put(&self, out: &mut Vec<u8>) {
        self.0.put(out);
        self.1.put(out);
        self.2.put(out);
    }
    fn get(input: &mut &[u8]) -> Self {
        let a = A::get(input);
        let b = B::get(input);
        (a, b, C::get(input))
    }
}

impl<K: Wire + Hash + Eq, V: Wire> Wire for IndexMap<K, V> {
    fn put(&self, out: &mut Vec<u8>) {
        self.len().put(out);
        for (k, v) in self {
            k.put(out);
            v.put(out);
        }
    }
    fn get(input: &mut &[u8]) -> Self {
        let n = usize::get(input);
        (0..n).map(|_| { let k = K::get(input); (k, V::get(input)) }).collect()
    }
}

impl<A: Wire, B: Wire, C: Wire, D: Wire> Wire for (A, B, C, D) {
    fn put(&self, out: &mut Vec<u8>) {
        self.0.put(out);
        self.1.put(out);
        self.2.put(out);
        self.3.put(out);
    }
    fn get(input: &mut &[u8]) -> Self {
        let a = A::get(input);
        let b = B::get(input);
        let c = C::get(input);
        (a, b, c, D::get(input))
    }
}

impl Wire for Judged {
    fn put(&self, out: &mut Vec<u8>) {
        self.ci.put(out);
        self.k.put(out);
        self.box_.put(out);
        self.colour.put(out);
        self.again.put(out);
        self.ask.put(out);
        self.hidden.put(out);
    }
    fn get(input: &mut &[u8]) -> Self {
        let ci = usize::get(input);
        let k = usize::get(input);
        let box_ = Box4::get(input);
        let colour = Option::<Colour4>::get(input);
        let again = Vec::<usize>::get(input);
        let ask = bool::get(input);
        Judged { ci, k, box_, colour, again, ask, hidden: bool::get(input) }
    }
}

impl Wire for Ask {
    fn put(&self, out: &mut Vec<u8>) {
        match self {
            Ask::Unlike(a) => {
                out.push(0);
                a.put(out)
            }
            Ask::Shown(j) => {
                out.push(1);
                j.put(out)
            }
            Ask::Rules(r) => {
                out.push(2);
                r.put(out)
            }
            Ask::Ink(s, b) => {
                out.push(3);
                s.put(out);
                b.put(out)
            }
            Ask::Strokes(h) => {
                out.push(4);
                h.put(out)
            }
        }
    }
    fn get(input: &mut &[u8]) -> Self {
        match u8::get(input) {
            0 => Ask::Unlike(<IndexMap<AskKey, (String, Vec<i64>)> as Wire>::get(input)),
            1 => Ask::Shown(Vec::get(input)),
            2 => Ask::Rules(Vec::get(input)),
            4 => Ask::Strokes(f64::get(input)),
            _ => {
                let s = Box4::get(input);
                Ask::Ink(s, Vec::get(input))
            }
        }
    }
}
