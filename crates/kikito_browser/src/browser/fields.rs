//! Filling form fields: text, dates, lists and files.

use std::path::Path;
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

use super::{
    Gesture, Session, acting_session, await_element, gesture_at, has_element, js_string,
    locate_element, press_key, pretty, target_expression,
};
use crate::tools::{ToolResult, flag};

/// How long an editor that updates itself later has to show the typed text.
const EDITOR_WAIT: Duration = Duration::from_millis(600);

pub(crate) fn type_text(arguments: &Value) -> ToolResult {
    let text = arguments["text"]
        .as_str()
        .ok_or("parâmetro obrigatório ausente: text")?;
    let clear = arguments["clear"].as_bool().unwrap_or(true);
    let (named, x, y) = (
        has_element(arguments),
        arguments["x"].as_f64(),
        arguments["y"].as_f64(),
    );
    let place = match (named, x, y) {
        (true, None, None) => Place::Named(target_expression(arguments)?),
        (false, Some(x), Some(y)) => Place::Point(x, y),
        (false, None, None) => Place::Focused,
        (_, _, _) => {
            return Err(
                "informe um só campo: ref (de browser_read), label, selector, ou x e y juntos"
                    .to_owned(),
            );
        }
    };
    let mut session = acting_session(arguments)?;
    let given = place != Place::Focused;
    let element = match place {
        Place::Named(element) => element,
        Place::Point(x, y) => {
            // The page may scroll while it is filled, so the point is looked up only once.
            session.run(&format!("__kikito.pick({x}, {y})"))?;
            "__kikito.picked".to_owned()
        }
        Place::Focused => "__kikito.active()".to_owned(),
    };
    if given {
        await_element(&mut session, &element)?;
    }
    let field = session.run(&format!("__kikito.field({element})"))?;
    let name = field["name"].as_str().unwrap_or_default().to_owned();
    if field["disabled"] == true {
        return Err(format!("o campo {name} está desativado na página"));
    }
    if field["readonly"] == true {
        return Err(format!("o campo {name} é somente leitura"));
    }
    session.mark();
    let mut note = None;
    match field["kind"].as_str() {
        Some("select") => {
            session.acted = true;
            session.run(&format!("__kikito.choose({element}, {})", js_string(text)))?;
        }
        Some("native") => {
            session.acted = true;
            session.run(&format!("__kikito.assign({element}, {})", js_string(text)))?;
        }
        Some("text" | "editable") => {
            note = insert_text(&mut session, &element, given, text, clear)?;
        }
        Some("file") => {
            return Err(format!(
                "{name} é um campo de arquivo: use browser_upload com o caminho do arquivo"
            ));
        }
        Some("toggle") => {
            return Err(format!(
                "{name} é uma caixa ou opção de marcar: use browser_click"
            ));
        }
        _ if given => {
            return Err(format!(
                "{name} não é um campo de texto. Rode browser_read e escolha um input, textarea ou \
                 select."
            ));
        }
        _ => {
            return Err(
                "nenhum campo está em foco. Informe ref (de browser_read) ou selector.".to_owned(),
            );
        }
    }
    let value = session.run(&format!("__kikito.value({element})"))?;
    if flag(arguments, "submit") {
        press_key(&mut session, "Enter")?;
        session.wait_until_loaded(Duration::from_secs(5));
    }
    let mut info = session.outcome();
    info["field"] = json!(name);
    info["value"] = value;
    if let Some(note) = note {
        info["note"] = json!(note);
    }
    pretty(&info)
}

#[derive(PartialEq)]
enum Place {
    Named(String),
    Point(f64, f64),
    Focused,
}

/// Types into the element as a keyboard would and checks that it took the text. Returns a note
/// when the field kept something else.
fn insert_text(
    session: &mut Session,
    element: &str,
    click: bool,
    text: &str,
    clear: bool,
) -> Result<Option<&'static str>, String> {
    if click {
        let point = locate_element(session, element)?;
        if point.cover.is_none() {
            gesture_at(session, point.x, point.y, Gesture::Click)?;
        }
    }
    session.run(&format!("__kikito.prepare({element}, {clear})"))?;
    if clear {
        press_key(session, "Delete")?;
    }
    let before = session.run(&format!("__kikito.value({element})"))?;
    if text.is_empty() {
        return Ok((!before.as_str().unwrap_or_default().trim().is_empty())
            .then_some("o campo não ficou vazio"));
    }
    session.call("Input.insertText", json!({ "text": text }))?;
    let accepted = format!("__kikito.accepts({element}, {})", js_string(text));
    let mut waited = Duration::ZERO;
    while session.run(&accepted)? != json!(true) {
        if waited >= EDITOR_WAIT {
            let after = session.run(&format!("__kikito.value({element})"))?;
            if after == before {
                return Err(
                    "o campo não aceitou o texto. Clique nele com browser_click, confira com \
                     browser_read e tente de novo."
                        .to_owned(),
                );
            }
            return Ok(Some("o campo mudou o texto digitado; confira value"));
        }
        thread::sleep(Duration::from_millis(30));
        waited += Duration::from_millis(30);
    }
    Ok(None)
}

pub(crate) fn upload(arguments: &Value) -> ToolResult {
    let files = file_list(arguments)?;
    let mut session = acting_session(arguments)?;
    let element = if has_element(arguments) {
        target_expression(arguments)?
    } else {
        match session.run("__kikito.fileInputs().length")?.as_u64() {
            Some(1) => "__kikito.fileInputs()[0]".to_owned(),
            Some(0) | None => {
                return Err(
                    "a página não tem campo de arquivo. Passe em ref o botão que abre a escolha de \
                     arquivo."
                        .to_owned(),
                );
            }
            Some(count) => {
                return Err(format!(
                    "a página tem {count} campos de arquivo. Escolha um com ref ou selector (veja \
                     browser_read)."
                ));
            }
        }
    };
    await_element(&mut session, &element)?;
    session.mark();
    let field = session.run(&format!("__kikito.field({element})"))?;
    let destination = if field["kind"] == "file" {
        if field["disabled"] == true {
            return Err("o campo de arquivo está desativado na página".to_owned());
        }
        if files.len() > 1 && field["multiple"] != true {
            return Err("este campo aceita só um arquivo".to_owned());
        }
        json!({ "objectId": session.handle(&element)? })
    } else {
        let point = locate_element(&mut session, &element)?;
        gesture_at(&mut session, point.x, point.y, Gesture::Click)?;
        let chooser = session.wait_file_chooser().ok_or(
            "o elemento não abriu a escolha de arquivo. Passe em ref o campo de arquivo ou o botão \
             que a abre.",
        )?;
        if files.len() > 1 && chooser["mode"] != "selectMultiple" {
            return Err("este campo aceita só um arquivo".to_owned());
        }
        json!({ "backendNodeId": chooser["backendNodeId"] })
    };
    let mut request = destination;
    request["files"] = json!(files);
    session.call("DOM.setFileInputFiles", request)?;
    if field["kind"] == "file" {
        // Some pages take the file and empty the field at once, which is not a failure.
        let kept = session.run(&format!("({element}).files.length"));
        if kept.is_ok_and(|kept| kept.as_u64() != Some(files.len() as u64)) {
            let mut info = session.outcome();
            info["note"] =
                json!("a página já recolheu os arquivos do campo; confira com browser_read");
            return pretty(&info);
        }
    }
    let mut info = session.outcome();
    info["files"] = json!(files);
    pretty(&info)
}

pub(crate) fn file_list(arguments: &Value) -> Result<Vec<String>, String> {
    let files: Vec<&str> = arguments["files"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    if files.is_empty() {
        return Err("informe em files o caminho completo de ao menos um arquivo".to_owned());
    }
    files
        .into_iter()
        .map(|file| {
            let path = Path::new(file);
            if !path.is_absolute() {
                return Err(format!("{file} precisa ser um caminho completo"));
            }
            if !path.is_file() {
                return Err(format!("arquivo não encontrado: {file}"));
            }
            // The browser takes only the separators of the system.
            Ok(if cfg!(windows) {
                file.replace('/', "\\")
            } else {
                file.to_owned()
            })
        })
        .collect()
}
