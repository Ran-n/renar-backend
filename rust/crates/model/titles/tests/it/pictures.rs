/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:03.495264
+ Revised: 	2026/12/25 16:38:39.122717
*/

use renar_model_titles::{
    StoredPicture, artwork_id, artwork_of_source, artwork_path, is_shared_poster, stored_picture,
};
use serde_json::json;

use crate::same;

#[test]
fn a_picture_to_choose_is_called_what_python_calls_it() {
    same("files", |path| json!(artwork_id(path)));
    same("artwork", |id| json!(artwork_path(id)));
}

#[test]
fn a_stored_address_is_read_as_python_reads_it() {
    same("addresses", |address| {
        let place = stored_picture(address).map(|picture| match picture {
            StoredPicture::Catalogue(file) => json!(["tmdb", file]),
            StoredPicture::Cover(cover) => json!(["cover", cover]),
            StoredPicture::Tvdb(address) => json!(["tvdb", address]),
        });
        json!([place, is_shared_poster(address), artwork_of_source(address)])
    });
}
