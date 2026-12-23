use std::collections::HashMap;
use std::fmt;
use std::marker::PhantomData;

use serde::de;

use crate::uri::Uri;

pub(crate) fn deserialize<'de, D, V>(deserializer: D) -> Result<Option<HashMap<Uri, V>>, D::Error>
where
    D: serde::Deserializer<'de>,
    V: de::DeserializeOwned,
{
    struct UrlMapVisitor<V> {
        _marker: PhantomData<V>,
    }

    impl<V: de::DeserializeOwned> Default for UrlMapVisitor<V> {
        fn default() -> Self {
            UrlMapVisitor { _marker: PhantomData }
        }
    }
    impl<'de, V: de::DeserializeOwned> de::Visitor<'de> for UrlMapVisitor<V> {
        type Value = HashMap<Uri, V>;

        fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
            formatter.write_str("map")
        }

        fn visit_map<M>(self, mut visitor: M) -> Result<Self::Value, M::Error>
        where
            M: de::MapAccess<'de>,
        {
            let mut values = HashMap::with_capacity(visitor.size_hint().unwrap_or(0));

            // While there are entries remaining in the input, add them
            // into our map.
            while let Some((key, value)) = visitor.next_entry::<Uri, _>()? {
                values.insert(key, value);
            }

            Ok(values)
        }
    }

    struct OptionUrlMapVisitor<V> {
        _marker: PhantomData<V>,
    }
    impl<V: de::DeserializeOwned> Default for OptionUrlMapVisitor<V> {
        fn default() -> Self {
            OptionUrlMapVisitor { _marker: PhantomData }
        }
    }
    impl<'de, V: de::DeserializeOwned> de::Visitor<'de> for OptionUrlMapVisitor<V> {
        type Value = Option<HashMap<Uri, V>>;

        fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
            formatter.write_str("option")
        }

        #[inline]
        fn visit_unit<E>(self) -> Result<Self::Value, E>
        where
            E: de::Error,
        {
            Ok(None)
        }

        #[inline]
        fn visit_none<E>(self) -> Result<Self::Value, E>
        where
            E: de::Error,
        {
            Ok(None)
        }

        #[inline]
        fn visit_some<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
        where
            D: serde::Deserializer<'de>,
        {
            deserializer.deserialize_map(UrlMapVisitor::<V>::default()).map(Some)
        }
    }

    // Instantiate our Visitor and ask the Deserializer to drive
    // it over the input data, resulting in an instance of MyMap.
    deserializer.deserialize_option(OptionUrlMapVisitor::default())
}

#[allow(clippy::ref_option)] // signature required by `#[serde(with)]`
pub(crate) fn serialize<S, V>(changes: &Option<HashMap<Uri, V>>, serializer: S) -> Result<S::Ok, S::Error>
where
    S: serde::Serializer,
    V: serde::Serialize,
{
    use serde::ser::SerializeMap as _;

    match *changes {
        Some(ref changes) => {
            let mut map = serializer.serialize_map(Some(changes.len()))?;
            for (k, v) in changes {
                map.serialize_entry(k, v)?;
            }
            map.end()
        }
        None => serializer.serialize_none(),
    }
}
