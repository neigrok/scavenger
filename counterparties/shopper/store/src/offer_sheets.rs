use std::time::{Duration, Instant};

use async_trait::async_trait;
use shopper_actions::choosing::offer_queries::{OfferQueries, QueryError};
use shopper_actions::repositories::StoreError;
use shopper_domain::buying::value::Value;
use shopper_domain::choosing::sheet::Sheet;
use sqlx::sqlite::{SqliteConnectOptions, SqliteRow};
use sqlx::{
    AssertSqlSafe, Column, ConnectOptions, Connection, Executor, Row, SqlSafeStr, TypeInfo,
    ValueRef,
};

// asks each query of a database of its own, in memory and holding nothing but the offers, so there is nothing else for
// a query to reach or to spoil
pub struct OfferSheets {
    longest: Duration,
}

impl OfferSheets {
    const STEPS_BETWEEN_LOOKS: i32 = 10_000;

    // the longest a query may run
    pub fn new(longest: Duration) -> Self {
        Self { longest }
    }

    // a query is one SELECT, asked inside another: that alone keeps out every statement that isn't one
    fn select(query: &str) -> Result<String, QueryError> {
        let query = query.trim().trim_end_matches(';').trim_end();
        let first = query.split_whitespace().next().unwrap_or_default().to_uppercase();
        if !["SELECT", "WITH"].contains(&first.as_str()) || query.contains(';') {
            return Err(QueryError::Refused(
                "it has to be one SELECT over the table offers, with no \";\" in it".to_owned(),
            ));
        }

        // on lines of their own: a comment at its end would take the bracket with it
        Ok(format!("SELECT * FROM (\n{query}\n)"))
    }

    fn row(row: &SqliteRow) -> Result<Vec<Option<Value>>, sqlx::Error> {
        let cells = (0..row.columns().len()).map(|index| {
            let kind = row.try_get_raw(index)?;
            if kind.is_null() {
                return Ok(None);
            }

            let value = match kind.type_info().name() {
                "INTEGER" => Value::number(row.try_get_unchecked::<i64, _>(index)? as f64),
                "REAL" => Value::number(row.try_get_unchecked::<f64, _>(index)?),
                _ => Value::text(&row.try_get_unchecked::<String, _>(index)?),
            };
            Ok(Some(value))
        });

        cells.collect()
    }
}

#[async_trait]
impl OfferQueries for OfferSheets {
    async fn ask(&self, offers: &Sheet, query: &str) -> Result<Sheet, QueryError> {
        let query = Self::select(query)?;
        let broken = |error: sqlx::Error| StoreError::new("lay out the offers", &error.to_string());

        let mut connection =
            SqliteConnectOptions::new().in_memory(true).connect().await.map_err(broken)?;
        let columns = offers.columns().iter().map(|column| format!("\"{column}\""));
        let columns = columns.collect::<Vec<_>>().join(", ");
        let places = vec!["?"; offers.columns().len()].join(", ");
        let mut transaction = connection.begin().await.map_err(broken)?;
        sqlx::query(AssertSqlSafe(format!("CREATE TABLE offers ({columns})")))
            .execute(&mut *transaction)
            .await
            .map_err(broken)?;
        let insert = format!("INSERT INTO offers VALUES ({places})");
        for row in offers.rows() {
            let mut insert = sqlx::query(AssertSqlSafe(insert.clone()));
            for cell in row {
                insert = match cell {
                    Some(Value::Number(number)) if number.value().fract() == 0.0 => {
                        insert.bind(number.value() as i64)
                    }
                    Some(Value::Number(number)) => insert.bind(number.value()),
                    Some(Value::Text(text)) => insert.bind(text.clone()),
                    Some(Value::Flag(flag)) => insert.bind(i64::from(*flag)),
                    None => insert.bind(None::<i64>),
                };
            }
            insert.execute(&mut *transaction).await.map_err(broken)?;
        }
        transaction.commit().await.map_err(broken)?;

        let until = Instant::now() + self.longest;
        let mut handle = connection.lock_handle().await.map_err(broken)?;
        handle.set_progress_handler(Self::STEPS_BETWEEN_LOOKS, move || Instant::now() < until);
        drop(handle);

        let refused = |error: sqlx::Error| match error.as_database_error() {
            Some(error) if error.message() == "interrupted" => {
                QueryError::Refused("it ran too long".to_owned())
            }
            Some(error) => QueryError::Refused(error.message().to_owned()),
            None => QueryError::Refused(error.to_string()),
        };
        let described = connection
            .describe(AssertSqlSafe(query.clone()).into_sql_str())
            .await
            .map_err(refused)?;
        let columns = described.columns().iter().map(|column| column.name().to_owned()).collect();
        let found =
            sqlx::query(AssertSqlSafe(query)).fetch_all(&mut connection).await.map_err(refused)?;
        let rows = found.iter().map(Self::row).collect::<Result<_, _>>().map_err(refused)?;

        Ok(Sheet::new(columns, rows))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sofas() -> Sheet {
        let columns = ["number", "title", "price", "leather"].map(str::to_owned);
        let sofa = |number: f64, title: &str, price: Option<f64>, leather: Option<bool>| {
            vec![
                Some(Value::number(number)),
                Some(Value::text(title)),
                price.map(Value::number),
                leather.map(Value::Flag),
            ]
        };

        Sheet::new(
            columns.to_vec(),
            vec![
                sofa(1.0, "Blue sofa", Some(1000.0), Some(true)),
                sofa(2.0, "Red sofa", Some(500.5), None),
                sofa(3.0, "Green sofa", None, Some(false)),
            ],
        )
    }

    #[tokio::test]
    async fn a_query_sorts_counts_and_compares_offers_and_what_they_do_not_say_is_empty() {
        let sheets = OfferSheets::new(Duration::from_millis(200));

        let sorted =
            "SELECT number, title, price, leather FROM offers ORDER BY price DESC -- dearest first";
        let sorted = sheets.ask(&sofas(), sorted).await.unwrap();
        let counted = "WITH priced AS (SELECT * FROM offers WHERE price > 0) \
                       SELECT count(*) AS offers, avg(price) FROM priced;";
        let counted = sheets.ask(&sofas(), counted).await.unwrap();
        let none = sheets.ask(&sofas(), "SELECT number FROM offers WHERE price > 9000").await;

        assert_eq!(
            sorted.words(),
            "number | title | price | leather\n1 | Blue sofa | 1000 | 1\n2 | Red sofa | 500.5 | \n3 | Green sofa |  | 0"
        );
        assert_eq!(counted.words(), "offers | avg(price)\n2 | 750.25");
        assert_eq!(none.unwrap().words(), "number\n(no rows)");
    }

    #[tokio::test]
    async fn a_query_that_is_no_single_select_or_never_ends_is_refused_with_why() {
        let sheets = OfferSheets::new(Duration::from_millis(200));
        let queries = [
            "DROP TABLE offers",
            "ATTACH DATABASE '/tmp/other.db' AS other",
            "SELECT 1); DELETE FROM offers; SELECT (1",
            "SELECT colour FROM offers",
            "SELECT * FROM people",
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n) SELECT count(*) FROM n",
        ];

        let mut refused = Vec::new();
        for query in queries {
            refused.push(sheets.ask(&sofas(), query).await.unwrap_err().to_string());
        }

        let no_select = "the query doesn't run: it has to be one SELECT over the table offers, with no \";\" in it";
        assert_eq!(
            refused,
            [
                no_select,
                no_select,
                no_select,
                "the query doesn't run: no such column: colour",
                "the query doesn't run: no such table: people",
                "the query doesn't run: it ran too long",
            ]
        );
    }
}
