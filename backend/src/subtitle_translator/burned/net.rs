//! Runs a neural network (an ONNX file) with what Windows has for it: Windows
//! ML, on the graphics card or the processor. Nothing is shipped for this.

use std::path::Path;

use windows::AI::MachineLearning::{
    LearningModel, LearningModelBinding, LearningModelDevice, LearningModelDeviceKind, LearningModelSession, LearningModelSessionOptions, TensorFloat,
};
use windows::Win32::System::WinRT::ML::{ILearningModelSessionOptionsNative, ILearningModelSessionOptionsNative1};
use windows::core::{HSTRING, Interface};
use windows_collections::IIterable;

/// Processor threads for a network that runs on the processor: several do at the same time.
const THREADS: u32 = 2;
/// Sizes that stay prepared: each takes a few seconds, and memory on the graphics card.
const PREPARED: usize = 3;

type Sizes = Vec<(&'static str, u32)>;

pub(super) struct Net {
    model: LearningModel,
    device: LearningModelDevice,
    graphics: bool,
    output: HSTRING,
    /// The latest last.
    sessions: Vec<(Sizes, LearningModelSession)>,
}

/// Values of a network, with how many there are in each dimension.
pub(super) struct Tensor {
    pub shape: Vec<i64>,
    pub values: Vec<f32>,
}

impl Net {
    pub fn load(path: &Path, graphics: bool) -> Result<Self, String> {
        let load = || {
            let model = LearningModel::LoadFromFilePath(&HSTRING::from(path))?;
            let kind = if graphics { LearningModelDeviceKind::DirectXHighPerformance } else { LearningModelDeviceKind::Cpu };
            let device = LearningModelDevice::Create(kind)?;
            let output = model.OutputFeatures()?.GetAt(0)?.Name()?;
            windows::core::Result::Ok(Self { model, device, graphics, output, sessions: Vec::new() })
        };
        load().map_err(|error| format!("Windows could not load the model. {}", error.message()))
    }

    /// Runs it. `sizes` are the network's own names for dimensions that stay the
    /// same for a while: knowing them it needs a third less time.
    pub fn run(&mut self, sizes: Sizes, inputs: &[(&str, &[i64], &[f32])]) -> Result<Tensor, String> {
        self.evaluate(sizes, inputs).map_err(|error| format!("The model could not run. {}", error.message()))
    }

    fn evaluate(&mut self, sizes: Sizes, inputs: &[(&str, &[i64], &[f32])]) -> windows::core::Result<Tensor> {
        let prepared = match self.sessions.iter().position(|(known, _)| *known == sizes) {
            Some(at) => self.sessions.remove(at),
            None => {
                let options = LearningModelSessionOptions::new()?;
                for (name, size) in &sizes {
                    options.OverrideNamedDimension(&HSTRING::from(*name), *size)?;
                }
                if !self.graphics {
                    // By itself it takes every thread there is, and keeps them busy while it waits. An
                    // older Windows cannot be told: then it is only slower.
                    // SAFETY: plain calls on an object that lives for them.
                    unsafe {
                        let _ = options.cast::<ILearningModelSessionOptionsNative>().and_then(|options| options.SetIntraOpNumThreadsOverride(THREADS));
                        let _ = options.cast::<ILearningModelSessionOptionsNative1>().and_then(|options| options.SetIntraOpThreadSpinning(0));
                    }
                }
                if self.sessions.len() >= PREPARED {
                    self.sessions.remove(0).1.Close()?;
                }
                let session = LearningModelSession::CreateFromModelOnDeviceWithSessionOptions(&self.model, &self.device, &options)?;
                (sizes, session)
            }
        };
        self.sessions.push(prepared);
        let session = &self.sessions[self.sessions.len() - 1].1;
        let binding = LearningModelBinding::CreateFromSession(session)?;
        for (name, shape, values) in inputs {
            let shape: IIterable<i64> = IIterable::from(shape.to_vec());
            binding.Bind(&HSTRING::from(*name), &TensorFloat::CreateFromArray(&shape, values)?)?;
        }
        let result = session.Evaluate(&binding, &HSTRING::new())?;
        let tensor: TensorFloat = result.Outputs()?.Lookup(&self.output)?.cast()?;
        let shape = tensor.Shape()?.into_iter().collect();
        let view = tensor.GetAsVectorView()?;
        let mut values = vec![0.0; view.Size()? as usize];
        view.GetMany(0, &mut values)?;
        Ok(Tensor { shape, values })
    }
}
