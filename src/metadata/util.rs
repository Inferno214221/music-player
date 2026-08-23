#[allow(clippy::ptr_arg)]
pub fn vec_as_one<T>(vec: &Vec<T>) -> Option<&T> {
    slice_as_one(vec)
}

pub fn slice_as_one<T>(slice: &[T]) -> Option<&T> {
    match slice {
        [t] => Some(t),
        _ => None,
    }
}