use std::error::Error;

pub fn into_boxed_error(err: impl Error + Send + Sync + 'static) -> Box<dyn Error + Send + Sync> {
    Box::new(err) as Box<dyn Error + Send + Sync>
}

pub fn slice_as_one<T>(slice: &[T]) -> Option<&T> {
    match slice {
        [t] => Some(t),
        _ => None,
    }
}