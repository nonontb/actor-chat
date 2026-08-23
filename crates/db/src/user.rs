use crate::error::DBError;
use crate::sqlite::Sqlite;
use async_trait::async_trait;

#[derive(Debug)]
pub struct User {
    pub id: i64,
    pub display_name: String,
    pub login: String,
    pub password: String,
}

#[async_trait]
pub trait UserRepository {
    async fn create_user(
        &self,
        display_name: &str,
        login: &str,
        pwd: &str,
    ) -> Result<User, DBError>;
    async fn find_by_login(&self, login: &str) -> Result<User, DBError>;
    async fn find_all(&self) -> Result<Vec<User>, DBError>;
    async fn delete_user(&self, login: User) -> Result<u64, DBError>;
}

#[async_trait]
impl UserRepository for Sqlite {
    async fn create_user(
        &self,
        display_name: &str,
        login: &str,
        pwd: &str,
    ) -> Result<User, DBError> {
        let row = sqlx::query_as!(
            User,
            "INSERT INTO users (display_name, login, password) VALUES (?, ?, ?) RETURNING *",
            display_name,
            login,
            pwd
        )
        .fetch_one(&self.pool)
        .await
        .map_err(DBError::DatabaseError)?;

        Ok(row)
    }

    async fn find_by_login(&self, login: &str) -> Result<User, DBError> {
        sqlx::query_as!(
            User,
            "SELECT id as 'id!', display_name, login,  password
            FROM users WHERE login = ?",
            login
        )
        .fetch_optional(&self.pool)
        .await?
        .ok_or(DBError::NoRecord {
            field: String::from("login"),
            value: login.to_string(),
        })
    }

    async fn find_all(&self) -> Result<Vec<User>, DBError> {
        let all_users =
            sqlx::query_as!(User, "SELECT id, display_name, login, password FROM users")
                .fetch_all(&self.pool)
                .await?;

        if all_users.is_empty() {
            return Err(DBError::EmptyResult("User".to_string()));
        }
        Ok(all_users)
    }

    async fn delete_user(&self, user: User) -> Result<u64, DBError> {
        let res = sqlx::query!(
            "
            DELETE FROM users
            WHERE login = ?
            ",
            user.login
        )
        .execute(&self.pool)
        .await?;

        if res.rows_affected() == 0 {
            return Err(DBError::NoRecord {
                field: String::from("login"),
                value: user.login.to_string(),
            });
        }
        Ok(res.rows_affected())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sqlite::Sqlite;

    async fn in_memory_db() -> Sqlite {
        Sqlite::new("sqlite::memory:").await.expect("in-memory DB setup failed")
    }

    #[tokio::test]
    async fn create_user_returns_the_inserted_row() {
        let db = in_memory_db().await;
        let user = db.create_user("Alice", "alice", "hashed_pw").await.unwrap();

        assert_eq!(user.display_name, "Alice");
        assert_eq!(user.login, "alice");
        assert_eq!(user.password, "hashed_pw");
        assert!(user.id > 0);
    }

    #[tokio::test]
    async fn find_by_login_returns_the_correct_user() {
        let db = in_memory_db().await;
        db.create_user("Bob", "bob", "pw_bob").await.unwrap();

        let found = db.find_by_login("bob").await.unwrap();
        assert_eq!(found.login, "bob");
        assert_eq!(found.display_name, "Bob");
    }

    #[tokio::test]
    async fn find_by_login_returns_no_record_error_when_unknown() {
        let db = in_memory_db().await;

        let err = db.find_by_login("ghost").await.unwrap_err();
        assert!(
            matches!(err, DBError::NoRecord { .. }),
            "expected NoRecord, got: {err}"
        );
    }

    #[tokio::test]
    async fn duplicate_login_returns_a_database_error() {
        let db = in_memory_db().await;
        db.create_user("Alice", "alice", "pw1").await.unwrap();

        let err = db.create_user("Alice2", "alice", "pw2").await.unwrap_err();
        assert!(
            matches!(err, DBError::DatabaseError(_)),
            "expected DatabaseError on UNIQUE violation, got: {err}"
        );
    }

    #[tokio::test]
    async fn delete_user_removes_the_row() {
        let db = in_memory_db().await;
        let user = db.create_user("Carol", "carol", "pw").await.unwrap();

        let affected = db.delete_user(user).await.unwrap();
        assert_eq!(affected, 1);

        let err = db.find_by_login("carol").await.unwrap_err();
        assert!(matches!(err, DBError::NoRecord { .. }));
    }
}
