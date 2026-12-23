#![windows_subsystem = "windows"]
//! WebView2 baseline. SPIKE_SCROLL=1 scrolls the list from script.
use tao::{dpi::LogicalSize, event::{Event, WindowEvent}, event_loop::{ControlFlow, EventLoop}, window::WindowBuilder};

const HTML: &str = r##"<!doctype html><html dir=rtl lang=he><meta charset=utf8><style>
:root{color-scheme:light dark}*{box-sizing:border-box}body{margin:0;padding:14px;height:100vh;display:flex;gap:14px;background:#f3f4f7;font:14px Segoe UI}
section{background:#fff;border-radius:12px;overflow:auto;padding:14px}body.d{background:#15171c;color:#eceef3}.d section{background:#1f2229}
#p{width:340px}#l{flex:2}#v{flex:3}#l div{height:44px;line-height:44px}input{width:100%;height:38px;font-size:16px}canvas{width:100%}
i{position:fixed;left:0;top:0;width:12px;height:12px;background:#c81e5a}</style><body>
<section id=p><h2>מאגר הבגרויות</h2><input value="שאלה 12: פונקציה f(x)=e^x, חלק 2"><p>שאלה 1: גאומטרייה אנליטית<p>ענו על שלוש מן השאלות 1–5 (לכל שאלה – 33⅓ נקודות).<p>פונקציה f(x)=e^x, חלק 2<p><button onclick="document.body.classList.toggle('d')">מצב כהה</button></section>
<section id=l></section><section id=v><canvas width=1200 height=1700></canvas></section><i></i><script>
for(let i=0;i<300;i++){let d=document.createElement('div');d.textContent=`בגרות ${2004+i%22} · שאלון 35${String(7+i).padStart(3,0)} · שאלה ${i%5+1}: y=x²`;l.append(d)}
let c=document.querySelector('canvas').getContext('2d');c.fillStyle='#fff';c.fillRect(0,0,1200,1700);c.fillStyle='#282828';for(let y=100;y<1600;y+=34)for(let x=100;x<1100;x+=14)c.fillRect(x,y,8,12);
if(SCROLL){let n=0;setInterval(()=>{n=(n+20)%12000;l.scrollTop=n},33)}
</script>"##;

fn main() -> wry::Result<()> {
    let events = EventLoop::new();
    let window = WindowBuilder::new().with_title("Bagrut DB – WebView2 spike").with_inner_size(LogicalSize::new(1280.0, 800.0)).build(&events).unwrap();
    let html = HTML.replace("SCROLL", if std::env::var("SPIKE_SCROLL").is_ok() { "1" } else { "0" });
    let mut context = wry::WebContext::new(Some(std::env::temp_dir().join("spike-webview-data")));
    let _view = wry::WebViewBuilder::new_with_web_context(&mut context).with_html(html).build(&window)?;
    events.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        if let Event::WindowEvent { event: WindowEvent::CloseRequested, .. } = event {
            *flow = ControlFlow::Exit;
        }
    });
}
