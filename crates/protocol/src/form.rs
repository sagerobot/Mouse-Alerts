//! What a tool server asks the user for while an agent uses it (MCP calls it elicitation): something to fill in, a page to open, or
//! just a yes. The same for each program that passes it on; each has its own names around it.

use serde_json::{json, Map, Value};

use crate::{Decision, QuestionOption, QuestionSpec, Request, RequestKind, Response};

/// The answer to something that may stay empty.
const EMPTY: &str = "Leave it empty";

/// What it asks, whoever passed it on.
#[derive(Debug, Clone, Default)]
pub struct Form {
    pub server: String,
    pub message: String,
    /// The page to open.
    pub url: Option<String>,
    /// What to fill in, as a JSON schema.
    pub schema: Value,
    /// The names of its fields from first to last, if it says.
    pub order: Vec<String>,
}

/// Agents that ask the user something themselves this way have such a field beside a choice, for an answer in the user's own words.
const OWN_WORDS: [&str; 2] = ["_custom", "_other"];

impl Form {
    /// Without those that go with another one.
    fn fields(&self) -> Vec<(&String, &Value)> {
        let all = self.schema["properties"].as_object();
        let goes_along = |name: &str| OWN_WORDS.iter().any(|end| name.strip_suffix(end).is_some_and(|of| all.is_some_and(|a| a.contains_key(of))));
        let mut fields: Vec<_> = all.into_iter().flatten().filter(|(name, _)| !goes_along(name)).collect();
        // Where the order got lost they are often numbered.
        let number = |name: &str| name.chars().filter(char::is_ascii_digit).collect::<String>().parse::<u32>().unwrap_or(0);
        fields.sort_by_key(|(name, _)| (self.order.iter().position(|o| o == *name).unwrap_or(usize::MAX), number(name)));
        fields
    }

    /// The field for the user's own words that goes with `name`.
    fn own_words(&self, name: &str) -> Option<String> {
        OWN_WORDS.iter().map(|end| format!("{name}{end}")).find(|n| self.schema["properties"][n].is_object())
    }

    /// Whether the agent itself asks, rather than a tool it uses.
    pub fn is_the_agents(&self) -> bool {
        self.fields().iter().any(|(name, _)| self.own_words(name).is_some())
    }

    fn is_required(&self, name: &str) -> bool {
        self.schema["required"].as_array().is_some_and(|all| all.iter().any(|r| r == name))
    }

    /// What to ask the user; whose chat it is has to be added.
    pub fn request(&self) -> Request {
        let server = if self.server.is_empty() { "A connected tool" } else { &self.server };
        if let Some(url) = &self.url {
            return Request {
                tool: server.into(), summary: format!("{server} wants you to open a web page"), detail: format!("{}\n\n{url}", self.message).trim().into(),
                yes: "Open the page".into(), ..Default::default()
            };
        }
        let questions: Vec<QuestionSpec> = self.fields().into_iter().map(|(name, field)| {
            let title = field["title"].as_str().unwrap_or(name);
            let question = format!("{title}\n{}", text(&field["description"]));
            let choices = choices(field);
            let selected = choices.iter().enumerate().filter(|(_, c)| is_default(field, &c.value)).map(|(i, _)| i).collect();
            let mut options: Vec<QuestionOption> = choices.into_iter().map(|c| QuestionOption { label: c.label, description: c.about }).collect();
            let is_several = field["type"] == "array";
            if !options.is_empty() && !is_several && !self.is_required(name) && self.own_words(name).is_none() {
                options.push(QuestionOption { label: EMPTY.into(), description: String::new() });
            }
            let value = if options.is_empty() { written(&field["default"]) } else { String::new() };
            let closed = !options.is_empty() && self.own_words(name).is_none();
            QuestionSpec { question: question.trim().into(), options, multi_select: is_several, selected, value, closed, required: self.is_required(name), ..Default::default() }
        }).collect();
        if questions.is_empty() {
            return Request { tool: server.into(), summary: format!("{server} asks"), detail: self.message.clone(), ..Default::default() };
        }
        Request {
            kind: RequestKind::Question, tool: server.into(), summary: format!("{server} asks"), detail: self.message.clone(), questions, can_refuse: true,
            ..Default::default()
        }
    }

    /// The user's answer, the way MCP has it.
    pub fn result(&self, response: &Response) -> Value {
        if response.decision != Decision::Allow {
            return json!({ "action": "decline" });
        }
        if self.url.is_some() {
            return json!({ "action": "accept" });
        }
        let mut content = Map::new();
        for ((name, field), answer) in self.fields().into_iter().zip(&response.answers) {
            let (value, rest) = given(field, answer);
            if let (Some(own), Some(rest)) = (self.own_words(name), rest) {
                content.insert(own, json!(rest));
            }
            if let Some(value) = value {
                content.insert(name.clone(), value);
            }
        }
        json!({ "action": "accept", "content": content })
    }
}

struct Choice {
    label: String,
    about: String,
    value: Value,
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}

/// What can be picked for `field`.
fn choices(field: &Value) -> Vec<Choice> {
    let choice = |label: &Value, about: &Value, value: Value| Choice {
        label: label.as_str().map_or_else(|| written(&value), String::from), about: text(about).into(), value,
    };
    if field["type"] == "boolean" {
        return vec![choice(&json!("Yes"), &Value::Null, json!(true)), choice(&json!("No"), &Value::Null, json!(false))];
    }
    let from = if field["type"] == "array" { &field["items"] } else { field };
    if let Some(titled) = from["oneOf"].as_array().or(from["anyOf"].as_array()) {
        return titled.iter().map(|c| choice(&c["title"], &c["description"], c["const"].clone())).collect();
    }
    from["enum"].as_array().into_iter().flatten().enumerate().map(|(i, v)| choice(&from["enumNames"][i], &Value::Null, v.clone())).collect()
}

fn is_default(field: &Value, value: &Value) -> bool {
    field["default"] == *value || field["default"].as_array().is_some_and(|all| all.contains(value))
}

fn written(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// What the user's `answer` stands for, and what is in it besides the choices. `question.ts` says "none" and "left blank" for nothing.
fn given<'a>(field: &Value, answer: &'a str) -> (Option<Value>, Option<&'a str>) {
    let answer = answer.trim();
    let choices = choices(field);
    if field["type"] == "array" {
        let (all, rest) = picked(if answer == "none" { "" } else { answer }, &choices);
        return (Some(json!(all)), Some(rest).filter(|r| !r.is_empty()));
    }
    if answer.is_empty() || answer == "left blank" || (answer == EMPTY && !choices.is_empty()) {
        return (None, None);
    }
    if !choices.is_empty() {
        let value = choices.into_iter().find(|c| c.label == answer).map(|c| c.value);
        let rest = value.is_none().then_some(answer);
        return (value, rest);
    }
    let value = match text(&field["type"]) {
        "integer" => answer.parse::<i64>().map_or(json!(answer), |n| json!(n)),
        "number" => answer.parse::<f64>().map_or(json!(answer), |n| json!(n)),
        _ => json!(answer),
    };
    (Some(value), None)
}

/// Those of `choices` in `answer`, which has them one after the other with commas between, as a label can have too. And what is left.
fn picked<'a>(answer: &'a str, choices: &[Choice]) -> (Vec<Value>, &'a str) {
    let mut rest = answer;
    let mut all = Vec::new();
    for choice in choices {
        let Some(after) = rest.strip_prefix(choice.label.as_str()) else { continue };
        if after.is_empty() || after.starts_with(", ") {
            all.push(choice.value.clone());
            rest = after.strip_prefix(", ").unwrap_or(after);
        }
    }
    (all, rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_form_becomes_questions_and_the_answers_go_back_by_name() {
        let form = Form { server: "github".into(), message: "New issue".into(), schema: json!({ "type": "object", "required": ["kind", "title"], "properties": {
            "title": { "type": "string", "title": "Title", "description": "In a few words" },
            "count": { "type": "integer", "default": 3 },
            "kind": { "type": "string", "enum": ["b", "f"], "enumNames": ["Bug", "Feature"], "default": "f" },
            "labels": { "type": "array", "items": { "anyOf": [{ "const": 1, "title": "Now, please" }, { "const": 2, "title": "Later" }, { "const": 3, "title": "Never" }] } },
            "private": { "type": "boolean" },
        } }), ..Default::default() };
        let request = form.request();
        let questions = &request.questions;
        let of = |start: &str| questions.iter().find(|q| q.question.starts_with(start)).unwrap();
        assert_eq!((request.summary.as_str(), of("Title").question.as_str(), of("count").value.as_str()), ("github asks", "Title\nIn a few words", "3"));
        assert_eq!((of("kind").selected.clone(), of("kind").options.len(), of("private").options.len(), of("labels").multi_select), (vec![1], 2, 3, true));
        let answers = questions.iter().map(|q| match q.question.split('\n').next().unwrap() {
            "Title" => "It breaks", "count" => "12", "kind" => "Bug", "labels" => "Now, please, Never", _ => EMPTY,
        }.to_string()).collect();
        assert_eq!(form.result(&Response { decision: Decision::Allow, answers }),
            json!({ "action": "accept", "content": { "title": "It breaks", "count": 12, "kind": "b", "labels": [1, 3] } }));
        assert_eq!(form.result(&Decision::Deny.into()), json!({ "action": "decline" }));
    }

    #[test]
    fn an_agents_own_questions_take_the_users_own_words() {
        let choice = |n: &str| json!({ "type": "string", "title": n, "oneOf": [{ "const": "1", "title": "Red", "description": "Warm" }, { "const": "2", "title": "Blue" }] });
        let words = json!({ "type": "string" });
        let form = Form { schema: json!({ "properties": {
            "q1": choice("One"), "q1_other": words, "q2": { "type": "array", "title": "Two", "items": { "anyOf": [{ "const": "a", "title": "A" }, { "const": "b", "title": "B" }] } }, "q2_other": words,
            "q10": choice("Ten"), "q10_other": words, "q11_other": { "type": "string", "title": "Eleven" },
        } }), ..Default::default() };
        let questions = form.request().questions;
        assert_eq!(questions.iter().map(|q| q.question.as_str()).collect::<Vec<_>>(), ["One", "Two", "Ten", "Eleven"]);
        assert_eq!((questions[0].options.len(), questions[0].options[0].description.as_str(), form.is_the_agents()), (2, "Warm", true));
        let answers = ["Blue", "B, and C", "Green", "Free"].map(String::from).into();
        assert_eq!(form.result(&Response { decision: Decision::Allow, answers })["content"],
            json!({ "q1": "2", "q2": ["b"], "q2_other": "and C", "q10_other": "Green", "q11_other": "Free" }));
    }

    #[test]
    fn a_page_or_just_a_yes_is_an_approval() {
        let page = Form { server: "drive".into(), url: Some("https://a.b/login".into()), ..Default::default() };
        let request = page.request();
        assert_eq!((request.kind, request.detail.as_str(), request.yes.as_str()), (RequestKind::Approval, "https://a.b/login", "Open the page"));
        assert_eq!(page.result(&Decision::Allow.into()), json!({ "action": "accept" }));
        let sure = Form { message: "Delete it?".into(), ..Default::default() };
        assert_eq!((sure.request().kind, sure.result(&Decision::Allow.into())), (RequestKind::Approval, json!({ "action": "accept", "content": {} })));
    }
}
