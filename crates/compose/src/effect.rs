//! Minimal effect graph nodes for `CompositionEffectFactory`: the compositor only needs to be
//! told which Direct2D effect it is and what its properties are.
use windows::core::*;
use windows::Foundation::{IPropertyValue, PropertyValue};
use windows::Graphics::Effects::{IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectSource_Impl, IGraphicsEffect_Impl};
use windows::Win32::Foundation::E_INVALIDARG;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::System::WinRT::Graphics::Direct2D::*;

pub enum Value {
    F32(f32),
    U32(u32),
    Bool(bool),
    F32Array(Vec<f32>),
}

#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
pub struct Effect {
    id: GUID,
    name: &'static str,
    values: Vec<Value>,
    source: IGraphicsEffectSource,
}

/// What the strength of `Effect::haze` is called.
pub const HAZE: &HSTRING = h!("Haze.BlurAmount");

impl Effect {
    pub fn saturation(source: IGraphicsEffectSource, amount: f32) -> IGraphicsEffect {
        Effect { id: CLSID_D2D1Saturation, name: "", values: vec![Value::F32(amount)], source }.into()
    }
    pub fn blur(source: IGraphicsEffectSource, sigma: f32) -> IGraphicsEffect {
        // Deviation, optimisation (balanced), border (hard: no transparent edge creeping in).
        Effect { id: CLSID_D2D1GaussianBlur, name: "", values: vec![Value::F32(sigma), Value::U32(1), Value::U32(1)], source }.into()
    }
    /// A blur that can become stronger and weaker, by `HAZE`. Its border is soft, as content is see-through there.
    pub fn haze(source: IGraphicsEffectSource) -> IGraphicsEffect {
        Effect { id: CLSID_D2D1GaussianBlur, name: "Haze", values: vec![Value::F32(0.0), Value::U32(1), Value::U32(0)], source }.into()
    }
    /// 5×4 row-major color matrix transform in premultiplied alpha space, with output clamped to [0, 1].
    pub fn color_matrix(source: IGraphicsEffectSource, matrix: [f32; 20]) -> IGraphicsEffect {
        Effect { id: CLSID_D2D1ColorMatrix, name: "", values: vec![Value::F32Array(matrix.to_vec()), Value::U32(1), Value::Bool(true)], source }.into()
    }
    /// Repeats its source in both axes (`D2D1_BORDER_EDGE_MODE_WRAP = 1`) for seamless tiling.
    pub fn border_wrap(source: IGraphicsEffectSource) -> IGraphicsEffect {
        Effect { id: CLSID_D2D1Border, name: "", values: vec![Value::U32(1), Value::U32(1)], source }.into()
    }
    /// Row-major 5×4 matrix that scales RGB by `gain` and adds `bias` while preserving alpha.
    pub fn scale_bias_matrix(gain: f32, bias: f32) -> [f32; 20] {
        [gain, 0.0, 0.0, 0.0, 0.0, gain, 0.0, 0.0, 0.0, 0.0, gain, 0.0, 0.0, 0.0, 0.0, 1.0, bias, bias, bias, 0.0]
    }
}

impl IGraphicsEffect_Impl for Effect_Impl {
    fn Name(&self) -> Result<HSTRING> {
        Ok(self.name.into())
    }
    fn SetName(&self, _: &HSTRING) -> Result<()> {
        Ok(())
    }
}
impl IGraphicsEffectSource_Impl for Effect_Impl {}
impl IGraphicsEffectD2D1Interop_Impl for Effect_Impl {
    fn GetEffectId(&self) -> Result<GUID> {
        Ok(self.id)
    }
    // The signature is not ours, so it cannot say that it is unsafe.
    #[allow(clippy::not_unsafe_ptr_arg_deref)]
    fn GetNamedPropertyMapping(&self, name: &PCWSTR, index: *mut u32, mapping: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING) -> Result<()> {
        // The compositor asks with a name and two places that are its own.
        let (name, index, mapping) = unsafe { (name.to_string()?, index.as_mut(), mapping.as_mut()) };
        let (Some(index), Some(mapping), "BlurAmount", "Haze") = (index, mapping, name.as_str(), self.name) else { return Err(E_INVALIDARG.into()) };
        (*index, *mapping) = (0, GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT);
        Ok(())
    }
    fn GetPropertyCount(&self) -> Result<u32> {
        Ok(self.values.len() as u32)
    }
    fn GetProperty(&self, i: u32) -> Result<IPropertyValue> {
        match self.values.get(i as usize) {
            Some(Value::F32(v)) => PropertyValue::CreateSingle(*v)?.cast(),
            Some(Value::U32(v)) => PropertyValue::CreateUInt32(*v)?.cast(),
            Some(Value::Bool(v)) => PropertyValue::CreateBoolean(*v)?.cast(),
            Some(Value::F32Array(v)) => PropertyValue::CreateSingleArray(v)?.cast(),
            None => Err(E_INVALIDARG.into()),
        }
    }
    fn GetSource(&self, _: u32) -> Result<IGraphicsEffectSource> {
        Ok(self.source.clone())
    }
    fn GetSourceCount(&self) -> Result<u32> {
        Ok(1)
    }
}
