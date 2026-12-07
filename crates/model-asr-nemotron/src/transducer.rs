//! The model's prediction and joint networks, run in Rust, so beam search sees all 4,096 token log-probabilities with
//! no call into a runtime for each step.

use crate::EngineError;
use crate::linear::linear_rows;
use crate::weights::{LstmLayer, Weights};

pub(crate) const VOCAB_SIZE: usize = 4096;
pub(crate) const BLANK: usize = 4095;
pub(crate) const ENCODED: usize = 1024;
pub(crate) const HIDDEN: usize = 640;
pub(crate) const GATES: usize = 4 * HIDDEN;
const ZERO_GATES: [f32; GATES] = [0.0; GATES];

#[derive(Clone)]
pub(crate) struct PredState {
    pub(crate) joint_pred: Vec<f32>,
    pub(crate) hidden: Vec<f32>,
    pub(crate) cell: Vec<f32>,
}

pub(crate) trait Transducer {
    fn start(&self) -> Result<PredState, EngineError>;
    fn advance(&self, state: &PredState, token: usize) -> Result<PredState, EngineError>;
    fn project_encoder(&self, step: &[f32]) -> Result<Vec<f32>, EngineError>;
    fn log_probs(&self, enc_proj: &[f32], states: &[&PredState], out: &mut [f32]) -> Result<(), EngineError>;
}

pub(crate) struct RustTransducer {
    weights: Weights,
    initial: PredState,
}

impl RustTransducer {
    pub(crate) fn new(weights: Weights) -> Result<Self, EngineError> {
        let zero =
            PredState { joint_pred: vec![0.0; HIDDEN], hidden: vec![0.0; 2 * HIDDEN], cell: vec![0.0; 2 * HIDDEN] };
        let mut this = Self { weights, initial: zero.clone() };
        this.initial = this.step_from(&zero, BLANK)?;
        Ok(this)
    }

    fn step_from(&self, state: &PredState, token: usize) -> Result<PredState, EngineError> {
        if token >= VOCAB_SIZE {
            return Err(EngineError(format!("no such token as {token}")));
        }
        let weights = &self.weights;
        let x0 = &weights.embed[token * HIDDEN..(token + 1) * HIDDEN];
        let mut hidden = vec![0.0; 2 * HIDDEN];
        let mut cell = vec![0.0; 2 * HIDDEN];
        lstm_step(
            x0,
            &state.hidden[..HIDDEN],
            &state.cell[..HIDDEN],
            &weights.layers[0],
            &mut hidden[..HIDDEN],
            &mut cell[..HIDDEN],
        );
        let h0: Vec<f32> = hidden[..HIDDEN].to_vec();
        lstm_step(
            &h0,
            &state.hidden[HIDDEN..],
            &state.cell[HIDDEN..],
            &weights.layers[1],
            &mut hidden[HIDDEN..],
            &mut cell[HIDDEN..],
        );
        let mut joint_pred = vec![0.0; HIDDEN];
        linear_rows(&hidden[HIDDEN..], 1, &weights.pred_weight, &weights.pred_bias, &mut joint_pred);
        Ok(PredState { joint_pred, hidden, cell })
    }
}

impl Transducer for RustTransducer {
    fn start(&self) -> Result<PredState, EngineError> {
        Ok(self.initial.clone())
    }

    fn advance(&self, state: &PredState, token: usize) -> Result<PredState, EngineError> {
        self.step_from(state, token)
    }

    fn project_encoder(&self, step: &[f32]) -> Result<Vec<f32>, EngineError> {
        if step.len() != ENCODED {
            return Err(EngineError(format!("encoder step has {} values, expected {ENCODED}", step.len())));
        }
        let mut proj = vec![0.0; HIDDEN];
        linear_rows(step, 1, &self.weights.enc_weight, &self.weights.enc_bias, &mut proj);
        Ok(proj)
    }

    fn log_probs(&self, enc_proj: &[f32], states: &[&PredState], out: &mut [f32]) -> Result<(), EngineError> {
        if enc_proj.len() != HIDDEN || out.len() != states.len() * VOCAB_SIZE {
            return Err(EngineError("joint inputs aren't the right shape".to_string()));
        }
        if states.is_empty() {
            return Ok(());
        }
        let mut joint_hidden = vec![0.0; states.len() * HIDDEN];
        for (row, state) in joint_hidden.as_chunks_mut::<HIDDEN>().0.iter_mut().zip(states.iter()) {
            for ((dst, &e), &p) in row.iter_mut().zip(enc_proj.iter()).zip(state.joint_pred.iter()) {
                *dst = (e + p).max(0.0);
            }
        }
        linear_rows(&joint_hidden, states.len(), &self.weights.out_weight, &self.weights.out_bias, out);
        for row in out.as_chunks_mut::<VOCAB_SIZE>().0 {
            log_softmax(row);
        }
        Ok(())
    }
}

/// The gates are in [`Weights`]' order.
fn lstm_step(input: &[f32], h_prev: &[f32], c_prev: &[f32], layer: &LstmLayer, h_out: &mut [f32], c_out: &mut [f32]) {
    let mut gates = [0.0_f32; GATES];
    let mut hh = [0.0_f32; GATES];
    linear_rows(input, 1, &layer.weight_ih, &layer.bias, &mut gates);
    linear_rows(h_prev, 1, &layer.weight_hh, &ZERO_GATES, &mut hh);
    for (gate, &rec) in gates.iter_mut().zip(hh.iter()) {
        *gate += rec;
    }
    for idx in 0..HIDDEN {
        let in_gate = sigmoid(gates[idx]);
        let forget_gate = sigmoid(gates[HIDDEN + idx]);
        let cell_gate = gates[2 * HIDDEN + idx].tanh();
        let out_gate = sigmoid(gates[3 * HIDDEN + idx]);
        let next_cell = forget_gate * c_prev[idx] + in_gate * cell_gate;
        c_out[idx] = next_cell;
        h_out[idx] = out_gate * next_cell.tanh();
    }
}

fn sigmoid(x: f32) -> f32 {
    1.0 / (1.0 + (-x).exp())
}

pub(crate) fn log_softmax(values: &mut [f32]) {
    let max = values.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let sum_exp: f32 = values.iter().map(|&v| (v - max).exp()).sum();
    let shift = max + sum_exp.ln();
    for v in values {
        *v -= shift;
    }
}

#[cfg(test)]
mod tests {
    use super::{BLANK, ENCODED, GATES, HIDDEN, RustTransducer, Transducer as _, VOCAB_SIZE};
    use crate::weights::{LstmLayer, Weights};

    #[test]
    fn runs_the_lstm_and_computes_normalized_log_probs() {
        let layer = || LstmLayer {
            weight_ih: vec![0.0; GATES * HIDDEN],
            weight_hh: vec![0.0; GATES * HIDDEN],
            bias: vec![0.0; GATES],
        };
        let weights = Weights {
            embed: vec![0.0; VOCAB_SIZE * HIDDEN],
            layers: [layer(), layer()],
            enc_weight: vec![0.0; HIDDEN * ENCODED],
            enc_bias: vec![1.0; HIDDEN],
            pred_weight: vec![0.0; HIDDEN * HIDDEN],
            pred_bias: vec![0.0; HIDDEN],
            out_weight: vec![0.0; VOCAB_SIZE * HIDDEN],
            out_bias: vec![0.0; VOCAB_SIZE],
        };

        let transducer = RustTransducer::new(weights).unwrap();
        let s0 = transducer.start().unwrap();
        assert!(s0.hidden.iter().all(|&v| v.abs() < 1e-6));
        let s1 = transducer.advance(&s0, 1).unwrap();
        assert!(transducer.advance(&s0, BLANK + 1).is_err());
        let enc = transducer.project_encoder(&vec![0.0; ENCODED]).unwrap();
        let mut out = vec![0.0; 2 * VOCAB_SIZE];
        transducer.log_probs(&enc, &[&s0, &s1], &mut out).unwrap();
        let prob_sum: f32 = out[..VOCAB_SIZE].iter().map(|&lp| lp.exp()).sum();
        assert!((prob_sum - 1.0).abs() < 1e-4, "sum={prob_sum}");
    }
}
