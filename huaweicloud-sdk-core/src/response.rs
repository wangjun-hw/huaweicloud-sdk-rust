//! Response trait implemented by all generated response models.

/// Common behaviour of generated response models.
///
/// Mirrors the `SdkResponse` base class of the Node.js SDK. Generated response models also
/// expose public `http_status_code` and `raw_body` fields; this trait allows the generic core
/// client to fill them in.
pub trait SdkResponse: Default {
    /// HTTP status code of the response.
    fn http_status_code(&self) -> Option<u16>;
    /// Set the HTTP status code.
    fn set_http_status_code(&mut self, status_code: u16);
    /// Raw response bytes for streamed/binary responses.
    fn raw_body(&self) -> Option<&[u8]> {
        None
    }
    /// Set raw response bytes for streamed/binary responses.
    fn set_raw_body(&mut self, _data: Vec<u8>) {}
}
