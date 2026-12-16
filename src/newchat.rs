use serde_json::{Value, json};
use std::collections::HashMap;

#[derive(Clone, Debug)]
pub struct Agent {
    pub id: String,
    pub label: String,
}

#[derive(Clone, Debug)]
pub struct Model {
    pub value: String,
    pub label: String,
    pub detail: String,
    pub is_default: bool,
    pub efforts: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Provider,
    Model,
    Effort,
    Prompt,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Last {
    pub agent: String,
    pub model: String,
    pub effort: String,
}

fn last_file() -> std::path::PathBuf {
    crate::paths::state_dir().join("tui-new-chat.json")
}

impl Last {
    pub fn load() -> Option<Last> {
        std::fs::read(last_file()).ok().and_then(|b| serde_json::from_slice(&b).ok())
    }

    pub fn save(&self) {
        if let Ok(text) = serde_json::to_vec(self) {
            let _ = std::fs::write(last_file(), text);
        }
    }
}

pub struct NewChat {
    pub agents: Result<Vec<Agent>, String>,
    pub agent: usize,
    pub models: HashMap<String, Result<Vec<Model>, String>>,
    pub model: usize,
    pub effort: usize,
    pub prompt: String,
    pub caret: usize,
    pub images: Vec<String>,
    pub field: Field,
    pub target: String,
    pub block_number: usize,
    pub sending: bool,
    pub last: Option<Last>,
}

impl NewChat {
    pub fn insert(&mut self, piece: &str) {
        crate::caret::insert(&mut self.prompt, &mut self.caret, piece);
    }

    pub fn new(prompt: String, target: String, block_number: usize) -> Self {
        NewChat {
            agents: Err("asking the hive which providers run here…".into()),
            agent: 0,
            models: HashMap::new(),
            model: 0,
            effort: 0,
            caret: prompt.len(),
            prompt,
            images: Vec::new(),
            field: Field::Prompt,
            target,
            block_number,
            sending: false,
            last: Last::load(),
        }
    }

    pub fn picked(&self) -> Last {
        let efforts = self.efforts();
        Last {
            agent: self.agent_id().unwrap_or_default(),
            model: self.chosen_model().map(|m| m.value.clone()).unwrap_or_default(),
            effort: if self.effort > 0 { efforts.get(self.effort).cloned().unwrap_or_default() } else { String::new() },
        }
    }

    pub fn agent_id(&self) -> Option<String> {
        self.agents.as_ref().ok().and_then(|a| a.get(self.agent)).map(|a| a.id.clone())
    }

    pub fn model_list(&self) -> Option<&Vec<Model>> {
        self.agent_id().and_then(|id| self.models.get(&id)).and_then(|m| m.as_ref().ok())
    }

    pub fn chosen_model(&self) -> Option<&Model> {
        self.model_list().and_then(|m| m.get(self.model))
    }

    pub fn efforts(&self) -> Vec<String> {
        let mut out = vec!["default".to_string()];
        if let Some(m) = self.chosen_model() {
            out.extend(m.efforts.iter().cloned());
        }
        out
    }

    pub fn set_agents(&mut self, agents: Result<Vec<Agent>, String>, prefer: &str) {
        if let Ok(list) = &agents {
            let last = self.last.as_ref().map(|l| l.agent.clone()).unwrap_or_default();
            self.agent = list
                .iter()
                .position(|a| !last.is_empty() && a.id == last)
                .or_else(|| list.iter().position(|a| a.id == prefer))
                .or_else(|| list.iter().position(|a| a.id == "claude"))
                .unwrap_or(0);
        }
        self.agents = agents;
        self.model = 0;
        self.effort = 0;
    }

    pub fn set_models(&mut self, agent: String, models: Result<Vec<Model>, String>) {
        let current = self.agent_id().as_deref() == Some(agent.as_str());
        let last = self.last.clone().filter(|l| l.agent == agent);
        if current {
            let list = models.as_ref().ok();
            self.model = list
                .and_then(|m| last.as_ref().and_then(|l| m.iter().position(|x| !l.model.is_empty() && x.value == l.model)))
                .or_else(|| list.and_then(|m| m.iter().position(|x| x.is_default)))
                .unwrap_or(0);
            self.effort = 0;
        }
        self.models.insert(agent, models);
        if current {
            if let Some(l) = last.filter(|l| !l.effort.is_empty()) {
                self.effort = self.efforts().iter().position(|e| *e == l.effort).unwrap_or(0);
            }
        }
    }

    pub fn fields(&self) -> Vec<Field> {
        let mut out = vec![Field::Provider, Field::Model];
        if self.efforts().len() > 1 {
            out.push(Field::Effort);
        }
        out.push(Field::Prompt);
        out
    }

    pub fn step_field(&mut self, delta: isize) {
        let all = self.fields();
        let at = all.iter().position(|f| *f == self.field).unwrap_or(0) as isize;
        let n = all.len() as isize;
        self.field = all[((at + delta) % n + n) as usize % n as usize];
    }

    pub fn options(&self) -> Vec<(String, String)> {
        match self.field {
            Field::Provider => self.agents.as_ref().map(|a| a.iter().map(|x| (x.label.clone(), String::new())).collect()).unwrap_or_default(),
            Field::Model => self.model_list().map(|m| m.iter().map(|x| (x.label.clone(), x.detail.clone())).collect()).unwrap_or_default(),
            Field::Effort => self.efforts().into_iter().map(|e| (e, String::new())).collect(),
            Field::Prompt => Vec::new(),
        }
    }

    pub fn chosen(&self) -> usize {
        match self.field {
            Field::Provider => self.agent,
            Field::Model => self.model,
            Field::Effort => self.effort,
            Field::Prompt => 0,
        }
    }

    pub fn move_choice(&mut self, delta: isize) -> Option<String> {
        let n = self.options().len() as isize;
        if n == 0 {
            return None;
        }
        let next = ((self.chosen() as isize + delta).clamp(0, n - 1)) as usize;
        match self.field {
            Field::Provider if next != self.agent => {
                self.agent = next;
                self.model = 0;
                self.effort = 0;
                let id = self.agent_id()?;
                if let Some(Ok(models)) = self.models.get(&id) {
                    self.model = models.iter().position(|m| m.is_default).unwrap_or(0);
                    return None;
                }
                return Some(id);
            }
            Field::Model if next != self.model => {
                self.model = next;
                self.effort = 0;
            }
            Field::Effort => self.effort = next,
            _ => {}
        }
        None
    }

    pub fn body(&self, prompt: &str, images: &[String]) -> Value {
        let model = self.chosen_model().filter(|m| !m.is_default).map(|m| m.value.clone()).unwrap_or_default();
        let efforts = self.efforts();
        let mut body = json!({
            "name": "",
            "prompt": prompt,
            "images": images,
            "where": "local",
            "model": model,
            "agent": self.agent_id().unwrap_or_else(|| "claude".into()),
            "structured": true,
            "account": "",
        });
        if self.effort > 0 {
            if let Some(effort) = efforts.get(self.effort) {
                body["effort"] = Value::String(effort.clone());
            }
        }
        body
    }
}

fn s(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).unwrap_or("").to_string()
}

pub fn fetch_agents() -> Result<Vec<Agent>, String> {
    let all = crate::api::get(&crate::paths::hive_socket(), "/api/providers")?;
    let list = all.get("providers").cloned().unwrap_or(all);
    let agents: Vec<Agent> = list
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| p.get("enabled").and_then(Value::as_bool) != Some(false) && p.get("ready").and_then(Value::as_bool) != Some(false))
        .map(|p| Agent { id: s(p, "id"), label: if s(p, "label").is_empty() { s(p, "id") } else { s(p, "label") } })
        .filter(|a| !a.id.is_empty())
        .collect();
    if agents.is_empty() { Err("no provider is ready on this machine".into()) } else { Ok(agents) }
}

pub fn models_of(reply: &Value) -> Result<Vec<Model>, String> {
    if let Some(e) = reply.get("error").and_then(Value::as_str) {
        return Err(e.to_string());
    }
    let models: Vec<Model> = reply
        .get("models")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|m| Model {
            value: s(m, "value"),
            label: if s(m, "label").is_empty() { s(m, "value") } else { s(m, "label") },
            detail: s(m, "description"),
            is_default: m.get("isDefault").and_then(Value::as_bool) == Some(true),
            efforts: m.get("efforts").and_then(Value::as_array).into_iter().flatten().map(|e| s(e, "value")).filter(|e| !e.is_empty()).collect(),
        })
        .collect();
    if models.is_empty() { Err("this provider offers no model here".into()) } else { Ok(models) }
}

pub fn fetch_models(agent: &str) -> Result<Vec<Model>, String> {
    let reply = crate::api::get(&crate::paths::hive_socket(), &format!("/api/catalog?agent={}", crate::seat::encode(agent)))?;
    models_of(&reply)
}

pub fn fetch_block_size() -> Option<usize> {
    let all = crate::api::get(&crate::paths::hive_socket(), "/api/config").ok()?;
    let config = all.get("config").cloned().unwrap_or(all);
    config.get("blockSize").and_then(Value::as_u64).map(|n| n as usize).filter(|n| (2..=6).contains(n))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chat() -> NewChat {
        let mut c = NewChat::new(String::new(), "b1".into(), 1);
        c.set_agents(Ok(vec![Agent { id: "claude".into(), label: "Claude".into() }, Agent { id: "codex".into(), label: "Codex".into() }]), "");
        let reply = json!({"models":[
            {"value":"default","label":"Default","isDefault":true,"efforts":[{"value":"low"},{"value":"high"}]},
            {"value":"sonnet","label":"Sonnet","efforts":[]}
        ]});
        c.set_models("claude".into(), models_of(&reply));
        c
    }

    #[test]
    fn opens_with_the_last_provider_model_and_effort() {
        let models = models_of(&serde_json::json!({"models": [
            {"value":"default","label":"Default","isDefault":true,"efforts":[{"value":"low"},{"value":"high"}]},
            {"value":"gemini-4-neon","label":"Gemini 4 Neon","efforts":[{"value":"low"},{"value":"xhigh"}]}
        ]}));
        let agents = Ok(vec![Agent { id: "claude".into(), label: "Claude".into() }, Agent { id: "antigravity".into(), label: "Antigravity".into() }]);
        let mut nc = NewChat::new(String::new(), "b".into(), 1);
        nc.last = Some(Last { agent: "antigravity".into(), model: "gemini-4-neon".into(), effort: "xhigh".into() });
        nc.set_agents(agents.clone(), "claude");
        assert_eq!(nc.agent_id().as_deref(), Some("antigravity"));
        nc.set_models("antigravity".into(), models.clone());
        assert_eq!(nc.chosen_model().unwrap().value, "gemini-4-neon");
        assert_eq!(nc.picked(), Last { agent: "antigravity".into(), model: "gemini-4-neon".into(), effort: "xhigh".into() });
        let mut fresh = NewChat::new(String::new(), "b".into(), 1);
        fresh.last = None;
        fresh.set_agents(agents, "claude");
        fresh.set_models("claude".into(), models);
        assert_eq!(fresh.agent_id().as_deref(), Some("claude"));
        assert!(fresh.chosen_model().unwrap().is_default);
    }

    #[test]
    fn builds_a_structured_spawn() {
        let mut c = chat();
        let body = c.body("fix it", &[]);
        assert_eq!(body["structured"], true);
        assert_eq!(body["agent"], "claude");
        assert_eq!(body["model"], "");
        assert!(body.get("effort").is_none());
        c.field = Field::Effort;
        c.move_choice(2);
        assert_eq!(c.body("x", &[])["effort"], "high");
        c.field = Field::Model;
        c.move_choice(1);
        let body = c.body("x", &[]);
        assert_eq!(body["model"], "sonnet");
        assert!(body.get("effort").is_none());
        assert!(!c.fields().contains(&Field::Effort));
    }

    #[test]
    fn changing_provider_asks_for_its_models() {
        let mut c = chat();
        c.field = Field::Provider;
        assert_eq!(c.move_choice(1), Some("codex".into()));
        assert_eq!(c.body("x", &[])["agent"], "codex");
        assert_eq!(c.move_choice(-1), None);
        assert_eq!(c.chosen_model().map(|m| m.value.clone()), Some("default".into()));
    }
}
