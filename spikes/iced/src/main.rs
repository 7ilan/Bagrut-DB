#![windows_subsystem = "windows"]
//! iced: only checks the caret and selection of text_input on Hebrew. Three fields, one focused per run.
//! SPIKE_CARET=n puts the caret at grapheme n; SPIKE_CARET=a,b selects.
use iced::widget::{column, operation, text, text_input};
use iced::{Element, Font, Task};

const SAMPLE: &str = "שאלה 12: פונקציה f(x)=e^x, חלק 2";

fn main() -> iced::Result {
    iced::application(boot, update, view).title("Bagrut DB – iced spike").default_font(Font::with_name("Segoe UI")).window_size((700.0, 200.0)).run()
}

fn boot() -> (String, Task<String>) {
    let v = std::env::var("SPIKE_CARET").unwrap_or("0".into());
    let n: Vec<usize> = v.split(',').map(|s| s.parse().unwrap()).collect();
    let place = if n.len() > 1 { operation::select_range("f", n[0], n[1]) } else { operation::move_cursor_to("f", n[0]) };
    (SAMPLE.into(), Task::batch([operation::focus("f"), place]))
}

fn update(state: &mut String, value: String) {
    *state = value;
}

fn view(state: &String) -> Element<'_, String> {
    column![text(SAMPLE), text_input("", state).id("f").on_input(|s| s).size(22)].padding(20).spacing(20).into()
}
