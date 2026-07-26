use crate::error::DBError;
use crate::sqlite::Sqlite;
use async_trait::async_trait;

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
        .map_err(|e| DBError::DatabaseError(e))?;

        Ok(row.into())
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
            value: String::from(format!("{login}")),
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
                value: String::from(format!("{}", user.login)),
            });
        }
        Ok(res.rows_affected())
    }
}
