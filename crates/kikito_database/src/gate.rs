//! Decides whether a statement only reads. Anything not recognized is refused.

use std::ops::ControlFlow;
use std::thread;

use sqlparser::ast::{
    BinaryOperator, Expr, LimitClause, ObjectName, ObjectNamePart, Query, Select, SetExpr,
    ShowCreateObject, Statement, TableFactor, UtilityOption, Value, Visit, Visitor,
};
use sqlparser::dialect::{MySqlDialect, PostgreSqlDialect};
use sqlparser::parser::Parser;

use crate::connection::Engine;
use crate::run::MAX_ROWS;

const MAX_SQL_CHARS: usize = 20_000;
/// Deeply nested SQL uses a lot of stack in the parser and when the tree is dropped.
const STACK_BYTES: usize = 32 * 1024 * 1024;

const ONE_READ: &str = "Só leitura: aceito um SELECT, SHOW ou EXPLAIN por vez.";
const NO_LOCKS: &str = "Só leitura: SELECT com FOR UPDATE ou FOR SHARE trava linhas, então não \
                        executo.";
const NO_INTO: &str = "Só leitura: SELECT com INTO grava o resultado, então não executo.";
const NO_HINTS: &str = "Só leitura: comentários /*! e /*+ mudam a execução no MySQL, então não \
                        executo.";
const NO_ANALYZE: &str = "Só leitura: aqui o EXPLAIN não aceita ANALYZE nem FORMAT.";

/// Statements that need another way of reading the answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Select,
    /// `SHOW`, `DESCRIBE` and `EXPLAIN`: few lines of text.
    Info,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Approved {
    pub(crate) sql: String,
    pub(crate) kind: Kind,
}

/// The statement to send, or why it was refused.
pub(crate) fn check(engine: Engine, sql: &str) -> Result<Approved, String> {
    let sql = sql.trim();
    if sql.is_empty() {
        return Err("Escreva uma consulta primeiro.".to_owned());
    }
    if sql.chars().count() > MAX_SQL_CHARS {
        return Err(format!(
            "A consulta passa de {MAX_SQL_CHARS} caracteres, então não executo."
        ));
    }
    if sql.contains('\0') {
        return Err(ONE_READ.to_owned());
    }
    if engine == Engine::MySql && ["/*!", "/*M!", "/*+"].iter().any(|mark| sql.contains(mark)) {
        return Err(NO_HINTS.to_owned());
    }
    thread::scope(|scope| {
        thread::Builder::new()
            .stack_size(STACK_BYTES)
            .spawn_scoped(scope, || classify(engine, sql))
            .map_err(|error| error.to_string())?
            .join()
            .unwrap_or_else(|_| Err(ONE_READ.to_owned()))
    })
}

fn classify(engine: Engine, sql: &str) -> Result<Approved, String> {
    let mut statements = match engine {
        Engine::Postgres => Parser::parse_sql(&PostgreSqlDialect {}, sql),
        Engine::MySql => Parser::parse_sql(&MySqlDialect {}, sql),
    }
    .map_err(|error| {
        let reason = error.to_string();
        let reason = reason.trim_start_matches("sql parser error: ");
        format!("Só leitura: não entendi este SQL por inteiro, então não executo. {reason}")
    })?;
    let (Some(statement), true) = (statements.pop(), statements.is_empty()) else {
        return Err(ONE_READ.to_owned());
    };
    let approved = classify_statement(engine, &statement, sql)?;
    let mut inspector = Inspector { engine, depth: 0 };
    match statement.visit(&mut inspector) {
        ControlFlow::Continue(()) => Ok(approved),
        ControlFlow::Break(reason) => Err(reason),
    }
}

fn classify_statement(
    engine: Engine,
    statement: &Statement,
    sql: &str,
) -> Result<Approved, String> {
    let refused = || Err(ONE_READ.to_owned());
    let info = || {
        Ok(Approved {
            sql: sql.to_owned(),
            kind: Kind::Info,
        })
    };
    match (engine, statement) {
        (Engine::Postgres, Statement::Query(_)) => Ok(Approved {
            sql: sql.to_owned(),
            kind: Kind::Select,
        }),
        (Engine::MySql, Statement::Query(query)) => {
            check_limit(query)?;
            Ok(Approved {
                sql: sql.to_owned(),
                kind: Kind::Select,
            })
        }
        (
            _,
            Statement::Explain {
                analyze,
                query_plan,
                estimate,
                statement,
                format,
                options,
                ..
            },
        ) => {
            if !matches!(statement.as_ref(), Statement::Query(_)) || *query_plan || *estimate {
                return refused();
            }
            let options_allowed = options.iter().flatten().all(is_harmless_option);
            if *analyze || format.is_some() || !options_allowed {
                return Err(NO_ANALYZE.to_owned());
            }
            info()
        }
        (Engine::Postgres, Statement::ShowVariable { variable }) => {
            // The parser skips punctuation here, so the statement is written again from scratch.
            let name = variable
                .iter()
                .map(|part| part.value.to_ascii_lowercase())
                .collect::<Vec<_>>()
                .join(" ");
            if !POSTGRES_SETTINGS.contains(&name.as_str()) {
                return Err(format!(
                    "Só leitura: SHOW {name} não está na lista de configurações que mostro."
                ));
            }
            Ok(Approved {
                sql: format!("SHOW {name}"),
                kind: Kind::Info,
            })
        }
        (Engine::MySql, Statement::ShowCreate { obj_type, obj_name }) => match obj_type {
            ShowCreateObject::Table | ShowCreateObject::View => {
                check_relation(engine, obj_name)?;
                info()
            }
            ShowCreateObject::Event
            | ShowCreateObject::Function
            | ShowCreateObject::Procedure
            | ShowCreateObject::Trigger => refused(),
        },
        (
            Engine::MySql,
            Statement::ShowColumns { .. }
            | Statement::ShowTables { .. }
            | Statement::ShowDatabases { .. }
            | Statement::ShowSchemas { .. }
            | Statement::ShowStatus { .. }
            | Statement::ExplainTable { .. },
        ) => info(),
        _ => refused(),
    }
}

fn is_harmless_option(option: &UtilityOption) -> bool {
    ["verbose", "costs", "settings", "summary"]
        .contains(&option.name.value.to_ascii_lowercase().as_str())
}

/// An explicit `LIMIT` wins over the one set in the MySQL session, so a large one is refused.
fn check_limit(query: &Query) -> Result<(), String> {
    let limit = match &query.limit_clause {
        Some(LimitClause::LimitOffset { limit, .. }) => limit.as_ref(),
        Some(LimitClause::OffsetCommaLimit { limit, .. }) => Some(limit),
        None => None,
    };
    let Some(limit) = limit else {
        return match query.body.as_ref() {
            SetExpr::Query(inner) => check_limit(inner),
            SetExpr::Select(_)
            | SetExpr::SetOperation { .. }
            | SetExpr::Values(_)
            | SetExpr::Insert(_)
            | SetExpr::Update(_)
            | SetExpr::Delete(_)
            | SetExpr::Merge(_)
            | SetExpr::Table(_) => Ok(()),
        };
    };
    let rows = match limit {
        Expr::Value(value) => match &value.value {
            Value::Number(text, _) => text.parse::<usize>().ok(),
            _ => None,
        },
        _ => None,
    };
    if rows.is_some_and(|rows| rows <= MAX_ROWS) {
        Ok(())
    } else {
        Err(format!(
            "Use um número de até {MAX_ROWS} no LIMIT da consulta."
        ))
    }
}

fn check_relation(engine: Engine, name: &ObjectName) -> Result<(), String> {
    let mut parts = Vec::new();
    for part in &name.0 {
        match part {
            ObjectNamePart::Identifier(ident) => parts.push(ident.value.to_lowercase()),
            ObjectNamePart::Function(_) => return Err(ONE_READ.to_owned()),
        }
    }
    let refused = match engine {
        Engine::Postgres => parts
            .last()
            .is_some_and(|table| POSTGRES_SECRETS.contains(&table.as_str())),
        Engine::MySql => parts.len() > 1 && parts[0] == "mysql",
    };
    if refused {
        return Err(format!(
            "Só leitura: {name} pode guardar senhas do servidor, então não leio."
        ));
    }
    Ok(())
}

fn check_function(engine: Engine, name: &ObjectName) -> Result<(), String> {
    let refused = || {
        Err(format!(
            "Só leitura: não sei se a função {name} só lê, então não executo."
        ))
    };
    let parts: Option<Vec<_>> = name.0.iter().map(ObjectNamePart::as_ident).collect();
    let function = match parts.as_deref() {
        Some([function]) => function,
        Some([schema, function])
            if engine == Engine::Postgres && schema.value.eq_ignore_ascii_case("pg_catalog") =>
        {
            function
        }
        _ => return refused(),
    };
    let lowercase = function.value.to_ascii_lowercase();
    // A quoted name with capitals is another function, created by someone.
    if function.quote_style.is_some() && lowercase != function.value {
        return refused();
    }
    let own = match engine {
        Engine::Postgres => POSTGRES_FUNCTIONS,
        Engine::MySql => MYSQL_FUNCTIONS,
    };
    let known = [COMMON_FUNCTIONS, own]
        .iter()
        .any(|list| list.contains(&lowercase.as_str()));
    if known { Ok(()) } else { refused() }
}

struct Inspector {
    engine: Engine,
    depth: usize,
}

fn flow(result: Result<(), String>) -> ControlFlow<String> {
    match result {
        Ok(()) => ControlFlow::Continue(()),
        Err(reason) => ControlFlow::Break(reason),
    }
}

fn refuse(reason: &str) -> ControlFlow<String> {
    ControlFlow::Break(reason.to_owned())
}

fn body_only_reads(body: &SetExpr) -> bool {
    match body {
        SetExpr::Select(_) | SetExpr::Query(_) | SetExpr::Values(_) => true,
        SetExpr::SetOperation { left, right, .. } => {
            body_only_reads(left) && body_only_reads(right)
        }
        SetExpr::Insert(_)
        | SetExpr::Update(_)
        | SetExpr::Delete(_)
        | SetExpr::Merge(_)
        | SetExpr::Table(_) => false,
    }
}

impl Visitor for Inspector {
    type Break = String;

    fn pre_visit_statement(&mut self, statement: &Statement) -> ControlFlow<String> {
        self.depth += 1;
        // The outer statement was already classified.
        if self.depth > 1 && !matches!(statement, Statement::Query(_)) {
            return refuse(ONE_READ);
        }
        ControlFlow::Continue(())
    }

    fn pre_visit_query(&mut self, query: &Query) -> ControlFlow<String> {
        if !query.locks.is_empty() {
            return refuse(NO_LOCKS);
        }
        let foreign_clause = query.for_clause.is_some()
            || query.settings.is_some()
            || query.format_clause.is_some()
            || !query.pipe_operators.is_empty();
        if foreign_clause || !body_only_reads(&query.body) {
            return refuse(ONE_READ);
        }
        ControlFlow::Continue(())
    }

    fn pre_visit_select(&mut self, select: &Select) -> ControlFlow<String> {
        if select.into.is_some() {
            return refuse(NO_INTO);
        }
        if self.engine == Engine::MySql && !select.optimizer_hints.is_empty() {
            return refuse(NO_HINTS);
        }
        ControlFlow::Continue(())
    }

    fn pre_visit_relation(&mut self, relation: &ObjectName) -> ControlFlow<String> {
        flow(check_relation(self.engine, relation))
    }

    fn pre_visit_table_factor(&mut self, table: &TableFactor) -> ControlFlow<String> {
        match table {
            TableFactor::Table {
                name,
                args: Some(_),
                ..
            }
            | TableFactor::Function { name, .. } => flow(check_function(self.engine, name)),
            TableFactor::Table { args: None, .. }
            | TableFactor::Derived { .. }
            | TableFactor::UNNEST { .. }
            | TableFactor::JsonTable { .. }
            | TableFactor::NestedJoin { .. } => ControlFlow::Continue(()),
            TableFactor::TableFunction { .. }
            | TableFactor::OpenJsonTable { .. }
            | TableFactor::Pivot { .. }
            | TableFactor::Unpivot { .. }
            | TableFactor::UnpivotExpr { .. }
            | TableFactor::MatchRecognize { .. }
            | TableFactor::XmlTable { .. }
            | TableFactor::SemanticView { .. } => refuse(ONE_READ),
        }
    }

    fn pre_visit_expr(&mut self, expr: &Expr) -> ControlFlow<String> {
        match expr {
            Expr::Function(function) => flow(check_function(self.engine, &function.name)),
            Expr::BinaryOp {
                op:
                    BinaryOperator::Assignment
                    | BinaryOperator::Custom(_)
                    | BinaryOperator::PGCustomBinaryOperator(_),
                ..
            } => {
                refuse("Só leitura: a consulta usa um operador que não conheço, então não executo.")
            }
            _ => ControlFlow::Continue(()),
        }
    }
}

const POSTGRES_SETTINGS: &[&str] = &[
    "client_encoding",
    "datestyle",
    "default_transaction_isolation",
    "effective_cache_size",
    "lc_collate",
    "lc_ctype",
    "maintenance_work_mem",
    "max_connections",
    "max_wal_size",
    "search_path",
    "server_encoding",
    "server_version",
    "server_version_num",
    "shared_buffers",
    "statement_timeout",
    "time zone",
    "timezone",
    "transaction isolation level",
    "transaction_isolation",
    "transaction_read_only",
    "wal_level",
    "work_mem",
];

/// Relations with passwords or with settings that may carry one.
const POSTGRES_SECRETS: &[&str] = &[
    "pg_authid",
    "pg_file_settings",
    "pg_hba_file_rules",
    "pg_settings",
    "pg_shadow",
    "pg_subscription",
    "pg_user_mapping",
    "pg_user_mappings",
    "user_mapping_options",
];

const COMMON_FUNCTIONS: &[&str] = &[
    "abs",
    "acos",
    "ascii",
    "asin",
    "atan",
    "atan2",
    "avg",
    "bit_and",
    "bit_length",
    "bit_or",
    "bit_xor",
    "ceil",
    "ceiling",
    "char_length",
    "character_length",
    "coalesce",
    "concat",
    "concat_ws",
    "cos",
    "cot",
    "count",
    "cume_dist",
    "current_date",
    "current_role",
    "current_time",
    "current_timestamp",
    "current_user",
    "degrees",
    "dense_rank",
    "exp",
    "first_value",
    "floor",
    "format",
    "greatest",
    "lag",
    "last_value",
    "lead",
    "least",
    "left",
    "length",
    "ln",
    "localtime",
    "localtimestamp",
    "log",
    "log10",
    "lower",
    "lpad",
    "ltrim",
    "max",
    "md5",
    "min",
    "mod",
    "now",
    "nth_value",
    "ntile",
    "nullif",
    "octet_length",
    "percent_rank",
    "pi",
    "position",
    "pow",
    "power",
    "radians",
    "rank",
    "regexp_instr",
    "regexp_like",
    "regexp_replace",
    "regexp_substr",
    "repeat",
    "replace",
    "reverse",
    "right",
    "round",
    "row_number",
    "rpad",
    "rtrim",
    "session_user",
    "sign",
    "sin",
    "sqrt",
    "stddev",
    "stddev_pop",
    "stddev_samp",
    "substr",
    "substring",
    "sum",
    "tan",
    "trim",
    "upper",
    "user",
    "var_pop",
    "var_samp",
    "variance",
    "version",
];

const POSTGRES_FUNCTIONS: &[&str] = &[
    "age",
    "any_value",
    "array_agg",
    "array_append",
    "array_cat",
    "array_dims",
    "array_length",
    "array_lower",
    "array_ndims",
    "array_position",
    "array_positions",
    "array_prepend",
    "array_remove",
    "array_replace",
    "array_to_json",
    "array_to_string",
    "array_upper",
    "bool_and",
    "bool_or",
    "btrim",
    "cardinality",
    "cbrt",
    "chr",
    "clock_timestamp",
    "col_description",
    "corr",
    "covar_pop",
    "covar_samp",
    "current_catalog",
    "current_database",
    "current_schema",
    "current_schemas",
    "date_bin",
    "date_part",
    "date_trunc",
    "decode",
    "div",
    "encode",
    "every",
    "extract",
    "format_type",
    "gen_random_uuid",
    "generate_series",
    "generate_subscripts",
    "get_byte",
    "has_column_privilege",
    "has_schema_privilege",
    "has_table_privilege",
    "initcap",
    "isfinite",
    "json_agg",
    "json_array_elements",
    "json_array_elements_text",
    "json_array_length",
    "json_build_array",
    "json_build_object",
    "json_each",
    "json_each_text",
    "json_extract_path",
    "json_extract_path_text",
    "json_object",
    "json_object_agg",
    "json_object_keys",
    "json_strip_nulls",
    "json_typeof",
    "jsonb_agg",
    "jsonb_array_elements",
    "jsonb_array_elements_text",
    "jsonb_array_length",
    "jsonb_build_array",
    "jsonb_build_object",
    "jsonb_each",
    "jsonb_each_text",
    "jsonb_exists",
    "jsonb_extract_path",
    "jsonb_extract_path_text",
    "jsonb_object",
    "jsonb_object_agg",
    "jsonb_object_keys",
    "jsonb_path_exists",
    "jsonb_path_match",
    "jsonb_path_query",
    "jsonb_path_query_array",
    "jsonb_path_query_first",
    "jsonb_pretty",
    "jsonb_set",
    "jsonb_strip_nulls",
    "jsonb_typeof",
    "justify_days",
    "justify_hours",
    "justify_interval",
    "lower_inc",
    "lower_inf",
    "make_date",
    "make_interval",
    "make_time",
    "make_timestamp",
    "make_timestamptz",
    "mode",
    "num_nonnulls",
    "num_nulls",
    "numnode",
    "obj_description",
    "percentile_cont",
    "percentile_disc",
    "pg_column_size",
    "pg_database_size",
    "pg_get_constraintdef",
    "pg_get_expr",
    "pg_get_functiondef",
    "pg_get_indexdef",
    "pg_get_triggerdef",
    "pg_get_userbyid",
    "pg_get_viewdef",
    "pg_indexes_size",
    "pg_relation_size",
    "pg_size_pretty",
    "pg_table_is_visible",
    "pg_table_size",
    "pg_total_relation_size",
    "pg_typeof",
    "phraseto_tsquery",
    "plainto_tsquery",
    "quote_ident",
    "quote_literal",
    "quote_nullable",
    "random",
    "range_agg",
    "regexp_count",
    "regexp_match",
    "regexp_matches",
    "regexp_split_to_array",
    "regexp_split_to_table",
    "regr_slope",
    "row",
    "row_to_json",
    "scale",
    "sha224",
    "sha256",
    "sha384",
    "sha512",
    "similarity",
    "split_part",
    "starts_with",
    "statement_timestamp",
    "string_agg",
    "string_to_array",
    "string_to_table",
    "strpos",
    "timeofday",
    "timezone",
    "to_char",
    "to_date",
    "to_hex",
    "to_json",
    "to_jsonb",
    "to_number",
    "to_regclass",
    "to_timestamp",
    "to_tsquery",
    "to_tsvector",
    "transaction_timestamp",
    "translate",
    "trunc",
    "ts_headline",
    "ts_rank",
    "ts_rank_cd",
    "unnest",
    "upper_inc",
    "upper_inf",
    "websearch_to_tsquery",
    "width_bucket",
];

const MYSQL_FUNCTIONS: &[&str] = &[
    "adddate",
    "addtime",
    "any_value",
    "bin",
    "bin_to_uuid",
    "bit_count",
    "char",
    "charset",
    "collation",
    "conv",
    "convert_tz",
    "crc32",
    "curdate",
    "curtime",
    "database",
    "date",
    "date_add",
    "date_format",
    "date_sub",
    "datediff",
    "day",
    "dayname",
    "dayofmonth",
    "dayofweek",
    "dayofyear",
    "elt",
    "field",
    "find_in_set",
    "from_base64",
    "from_days",
    "from_unixtime",
    "group_concat",
    "grouping",
    "hex",
    "hour",
    "if",
    "ifnull",
    "inet6_ntoa",
    "inet_aton",
    "inet_ntoa",
    "insert",
    "instr",
    "isnull",
    "json_array",
    "json_arrayagg",
    "json_contains",
    "json_contains_path",
    "json_depth",
    "json_extract",
    "json_keys",
    "json_length",
    "json_object",
    "json_objectagg",
    "json_overlaps",
    "json_pretty",
    "json_quote",
    "json_search",
    "json_type",
    "json_unquote",
    "json_valid",
    "json_value",
    "last_day",
    "lcase",
    "locate",
    "log2",
    "makedate",
    "maketime",
    "microsecond",
    "mid",
    "minute",
    "month",
    "monthname",
    "oct",
    "ord",
    "period_add",
    "period_diff",
    "quarter",
    "quote",
    "rand",
    "schema",
    "sec_to_time",
    "second",
    "sha",
    "sha1",
    "sha2",
    "soundex",
    "space",
    "std",
    "str_to_date",
    "strcmp",
    "subdate",
    "substring_index",
    "subtime",
    "sysdate",
    "system_user",
    "time",
    "time_format",
    "time_to_sec",
    "timediff",
    "timestamp",
    "timestampadd",
    "timestampdiff",
    "to_base64",
    "to_days",
    "to_seconds",
    "truncate",
    "ucase",
    "unhex",
    "unix_timestamp",
    "utc_date",
    "utc_time",
    "utc_timestamp",
    "uuid",
    "uuid_to_bin",
    "week",
    "weekday",
    "weekofyear",
    "year",
    "yearweek",
];

#[cfg(test)]
#[path = "gate_tests.rs"]
mod tests;
