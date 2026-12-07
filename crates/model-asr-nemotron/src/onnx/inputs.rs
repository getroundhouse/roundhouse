//! Holding what the engine gives a model to what the model says it takes, so a file exported otherwise fails with the
//! input it differs on, rather than with whatever ONNX Runtime makes of it.

use crate::EngineError;
use crate::parts::Input;

/// The type of an input's values, of those the engine gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Floats,
    Ints,
    /// Any other, which the engine never gives.
    Other,
}

impl Kind {
    pub(super) fn of(input: &Input<'_>) -> Self {
        match input {
            Input::Floats { .. } => Self::Floats,
            Input::Ints { .. } => Self::Ints,
        }
    }
}

/// `given` has each input the model `takes`, of its type, and nothing else, and each has as many values as its shape.
pub(super) fn check(takes: &[(String, Kind)], given: &[Input<'_>]) -> Result<(), EngineError> {
    for input in given {
        let (name, count, shape) = match input {
            Input::Floats { name, values, shape } => (*name, values.len(), *shape),
            Input::Ints { name, values, shape } => (*name, values.len(), *shape),
        };
        match takes.iter().find(|(wanted, _)| wanted == name) {
            None => return Err(EngineError(format!("the model takes no input named {name}"))),
            Some((_, kind)) if *kind != Kind::of(input) => {
                return Err(EngineError(format!("the model takes {name} as {kind:?}, not {:?}", Kind::of(input))));
            }
            Some(_) => {}
        }
        if count != shape.iter().product::<usize>() {
            return Err(EngineError(format!("{name} has {count} values for a shape of {shape:?}")));
        }
    }
    match takes.iter().find(|(wanted, _)| !given.iter().any(|input| name(input) == wanted)) {
        Some((missing, _)) => Err(EngineError(format!("the model takes {missing}, which it wasn't given"))),
        None => Ok(()),
    }
}

fn name<'a>(input: &Input<'a>) -> &'a str {
    let (Input::Floats { name, .. } | Input::Ints { name, .. }) = input;
    name
}

#[cfg(test)]
mod tests {
    use super::{Kind, check};
    use crate::parts::Input;

    #[test]
    fn inputs_are_held_to_the_names_types_and_counts_the_model_takes() {
        let takes = [("mel".to_string(), Kind::Floats), ("mask".to_string(), Kind::Ints)];
        let mel = Input::Floats { name: "mel", values: &[0.0; 4], shape: &[1, 2, 2] };
        let mask = Input::Ints { name: "mask", values: &[1; 4], shape: &[1, 2, 2] };

        assert!(check(&takes, &[mel, mask]).is_ok());
        let floats = Input::Floats { name: "mask", values: &[1.0; 4], shape: &[1, 2, 2] };
        assert!(check(&takes, &[mel, floats]).is_err(), "a mask of the wrong type");
        let short = Input::Ints { name: "mask", values: &[1; 3], shape: &[1, 2, 2] };
        assert!(check(&takes, &[mel, short]).is_err(), "too few values for its shape");
        assert!(check(&takes, &[mel]).is_err(), "no mask");
        let extra = Input::Ints { name: "prompt_id", values: &[0], shape: &[1] };
        assert!(check(&takes, &[mel, mask, extra]).is_err(), "an input the model doesn't take");
    }
}
