use crate::routes::chat::chat_route;
use crate::routes::chat_actor::ChatHandle;
use crate::routes::room::room_route;
use crate::routes::{health_route, user::user_route};
use crate::routes::user::UserHandle;

use warp::{Filter, Rejection, Reply};

pub fn all_routes(
    user_handle: UserHandle,
    chat_handle: ChatHandle,
) -> impl Filter<Extract = impl Reply, Error = Rejection> + Clone {
    health_route()
        .or(user_route(user_handle.clone()))
        .or(room_route(user_handle.clone(), chat_handle.clone()))
        .or(chat_route(user_handle, chat_handle))
}
