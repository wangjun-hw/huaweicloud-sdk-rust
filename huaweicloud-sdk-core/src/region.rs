//! Region definition.

/// A Huawei Cloud region and the endpoints that serve it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Region {
    /// Region id, e.g. `cn-north-4`.
    pub id: String,
    /// Endpoints for this region. The first one is used first; the second one is used as a
    /// failover endpoint by the client.
    pub endpoints: Vec<String>,
}

impl Region {
    /// Create a region from an id and a list of endpoints.
    pub fn new<I, S>(id: impl Into<String>, endpoints: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self {
            id: id.into(),
            endpoints: endpoints.into_iter().map(Into::into).collect(),
        }
    }
}
