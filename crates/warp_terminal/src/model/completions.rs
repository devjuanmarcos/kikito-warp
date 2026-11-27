use warp_completer::completer::{
    EngineFileType, Match, MatchedSuggestion, Suggestion, SuggestionType,
};

/// A completion result that was produced natively by the shell.
#[derive(Clone, Debug)]
pub struct ShellCompletion {
    name: String,
    description: Option<String>,
    suggestion_type: SuggestionType,
    file_type: Option<EngineFileType>,
}

/// Enum indicating which field of a [`ShellCompletion`] should be updated.
pub enum ShellCompletionUpdate {
    Description { value: String },
    FileType { value: EngineFileType },
}

impl ShellCompletion {
    pub fn new(name: String) -> Self {
        Self {
            name: name.trim().to_string(),
            description: None,
            suggestion_type: SuggestionType::Argument,
            file_type: None,
        }
    }

    pub fn update(&mut self, completion_update: ShellCompletionUpdate) {
        match completion_update {
            ShellCompletionUpdate::Description { value } => {
                if !value.is_empty() {
                    self.description = Some(value.trim().to_string());
                }
            }
            ShellCompletionUpdate::FileType { value } => self.file_type = Some(value),
        }
    }
}

impl From<ShellCompletion> for MatchedSuggestion {
    fn from(value: ShellCompletion) -> Self {
        let mut suggestion = Suggestion::with_same_display_and_replacement(
            value.name,
            value.description,
            value.suggestion_type,
            Default::default(),
        );
        suggestion.file_type = value.file_type;
        MatchedSuggestion::new(
            suggestion,
            Match::Prefix {
                is_case_sensitive: false,
            },
        )
    }
}
