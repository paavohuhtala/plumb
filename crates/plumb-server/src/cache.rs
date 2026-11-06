//! Values computed from an index and kept until the next index update.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use anyhow::Result;

/// Locks `m`, recovering the value from a panic in an earlier holder: every value behind these
/// locks stays consistent between statements.
pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One value per index generation. Callers asking while it is computed wait for it rather than
/// computing it again.
pub struct Cached<T>(Mutex<Option<(u64, Arc<T>)>>);

impl<T> Default for Cached<T> {
    fn default() -> Self {
        Self(Mutex::new(None))
    }
}

impl<T> Cached<T> {
    /// The value for `generation`, computed by `f` unless it already is.
    pub fn get_or_try_init(&self, generation: u64, f: impl FnOnce() -> Result<T>) -> Result<Arc<T>> {
        let mut slot = lock(&self.0);
        if let Some((g, value)) = slot.as_ref()
            && *g == generation
        {
            return Ok(value.clone());
        }
        let value = Arc::new(f()?);
        *slot = Some((generation, value.clone()));
        Ok(value)
    }

    /// The value for `generation` if it was already computed, without waiting for one being
    /// computed.
    pub fn peek(&self, generation: u64) -> Option<Arc<T>> {
        let slot = self.0.try_lock().ok()?;
        slot.as_ref().filter(|(g, _)| *g == generation).map(|(_, v)| v.clone())
    }

    /// The value for index generation `generation`, for a function that computes it when asked.
    pub fn at(&self, generation: u64) -> At<'_, T> {
        At {
            cache: self,
            generation,
        }
    }
}

/// A [`Cached`] value as of one index generation.
pub struct At<'a, T> {
    cache: &'a Cached<T>,
    generation: u64,
}

impl<T> At<'_, T> {
    /// The value, computed by `f` unless it already is.
    pub fn get(&self, f: impl FnOnce() -> Result<T>) -> Result<Arc<T>> {
        self.cache.get_or_try_init(self.generation, f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_once_per_generation() {
        let cached = Cached::default();
        let mut calls = 0;
        for generation in [0, 0, 1, 1, 0] {
            cached
                .get_or_try_init(generation, || {
                    calls += 1;
                    Ok(generation)
                })
                .unwrap();
        }
        assert_eq!(calls, 3);
    }

    #[test]
    fn keeps_nothing_after_a_failure() {
        let cached: Cached<u8> = Cached::default();
        assert!(cached.get_or_try_init(0, || anyhow::bail!("no")).is_err());
        assert_eq!(*cached.get_or_try_init(0, || Ok(7)).unwrap(), 7);
    }
}
