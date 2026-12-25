use super::*;

#[test]
fn values_become_the_text_people_expect() {
    let long = ColumnType::MYSQL_TYPE_LONG;
    assert_eq!(cell(Value::NULL, long), None);
    assert_eq!(cell(Value::Int(-7), long).as_deref(), Some("-7"));
    assert_eq!(
        cell(Value::Bytes("ação".into()), ColumnType::MYSQL_TYPE_BLOB).as_deref(),
        Some("ação")
    );
    assert_eq!(
        cell(Value::Bytes(vec![0xff, 0x00]), ColumnType::MYSQL_TYPE_BLOB).as_deref(),
        Some("0xff00")
    );
}

#[test]
fn dates_and_times_keep_their_shape() {
    let midnight = Value::Date(2026, 12, 25, 0, 0, 0, 0);
    assert_eq!(
        cell(midnight.clone(), ColumnType::MYSQL_TYPE_DATE).as_deref(),
        Some("2026-12-25")
    );
    assert_eq!(
        cell(midnight, ColumnType::MYSQL_TYPE_DATETIME).as_deref(),
        Some("2026-12-25 00:00:00")
    );
    assert_eq!(
        cell(
            Value::Time(true, 1, 2, 3, 4, 500),
            ColumnType::MYSQL_TYPE_TIME
        )
        .as_deref(),
        Some("-26:03:04.000500")
    );
}

#[test]
fn types_use_the_names_of_the_database() {
    assert_eq!(kind_name(ColumnType::MYSQL_TYPE_LONGLONG), "bigint");
    assert_eq!(kind_name(ColumnType::MYSQL_TYPE_VAR_STRING), "varchar");
    assert_eq!(kind_name(ColumnType::MYSQL_TYPE_JSON), "json");
}

#[test]
fn both_servers_report_a_timeout() {
    for code in TIMEOUT_CODES {
        let error = Error::MySqlError(mysql::MySqlError {
            state: "HY000".to_owned(),
            message: "interrupted".to_owned(),
            code,
        });
        assert_eq!(failure(error), Failure::Timeout);
    }
}
