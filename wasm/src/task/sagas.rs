//! A saga run's handle, as a handler uses it: start, signal, status, result
//! and interrupt.

use super::fx::SagaEffect;
use crate::def::ModelDef;
use crate::js;
use crate::shapes::{self, settled};
use alchemy_domain_test::dynamic::{DynEffects, Name, Val};
use alchemy_domain_test::effects::Effects;
use wasm_bindgen::prelude::*;

/// `fx.start`, `fx.signal`, `fx.status`, `fx.result` and `fx.interrupt`: a
/// saga run's handle.
pub(super) async fn saga_effect(
    def: &ModelDef,
    cx: &Effects,
    effect: SagaEffect,
) -> Result<JsValue, JsValue> {
    Ok(match effect {
        SagaEffect::Start { saga, key, input } => {
            let saga = &def.sagas[def.saga(&saga)?].name;
            cx.start_saga(saga, &key, Val::new(input)).await;
            JsValue::UNDEFINED
        }
        SagaEffect::Signal {
            saga,
            key,
            signal,
            value,
        } => {
            let saga = &def.sagas[def.saga(&saga)?].name;
            cx.signal_saga(saga, &key, &Name::from(signal), Val::new(value))
                .await;
            JsValue::UNDEFINED
        }
        SagaEffect::Status { saga, key } => {
            let saga = &def.sagas[def.saga(&saga)?].name;
            shapes::saga_status(cx.saga_status(saga, &key).await)?
        }
        SagaEffect::Result { saga, key } => {
            let saga = &def.sagas[def.saga(&saga)?].name;
            settled(cx.saga_result(saga, &key).await.map_err(js::interrupted)?)?
        }
        SagaEffect::Interrupt { saga, key } => {
            let saga = &def.sagas[def.saga(&saga)?].name;
            cx.interrupt_saga(saga, &key).await;
            JsValue::UNDEFINED
        }
    })
}
