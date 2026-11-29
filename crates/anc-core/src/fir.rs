/// Discrete-time Finite Impulse Response (FIR) filter.
#[derive(Debug, Clone)]
pub struct FirFilter {
    weights: Vec<f64>,
    buffer: Vec<f64>,
    head: usize,
}

impl FirFilter {
    /// Create a zero-initialized FIR filter of the given tap length (minimum 1).
    pub fn zeros(len: usize) -> Self {
        let len = len.max(1);
        Self {
            weights: vec![0.0; len],
            buffer: vec![0.0; len],
            head: 0,
        }
    }

    /// Create an FIR filter from explicit tap weights.
    pub fn from_weights(weights: Vec<f64>) -> Self {
        let weights = if weights.is_empty() {
            vec![0.0]
        } else {
            weights
        };
        let len = weights.len();
        Self {
            weights,
            buffer: vec![0.0; len],
            head: 0,
        }
    }

    pub fn len(&self) -> usize {
        self.weights.len()
    }

    pub fn is_empty(&self) -> bool {
        self.weights.is_empty()
    }

    pub fn weights(&self) -> &[f64] {
        &self.weights
    }

    pub fn weights_mut(&mut self) -> &mut [f64] {
        &mut self.weights
    }

    /// Clear the internal delay line (preserves weights).
    pub fn reset_state(&mut self) {
        self.buffer.fill(0.0);
        self.head = 0;
    }

    /// Clear both weights and delay line.
    pub fn reset_all(&mut self) {
        self.weights.fill(0.0);
        self.buffer.fill(0.0);
        self.head = 0;
    }

    /// Push one input sample and compute the FIR output:
    /// `y[n] = sum_{k=0}^{L-1} w[k] * x[n - k]`.
    pub fn process(&mut self, input: f64) -> f64 {
        let len = self.weights.len();
        let x = if input.is_finite() { input } else { 0.0 };
        self.buffer[self.head] = x;

        let mut acc = 0.0;
        let mut idx = self.head;
        for &w in &self.weights {
            acc += w * self.buffer[idx];
            if idx == 0 {
                idx = len - 1;
            } else {
                idx -= 1;
            }
        }

        self.head = (self.head + 1) % len;
        acc
    }

    /// Process a slice of samples and return the output vector.
    pub fn process_block(&mut self, inputs: &[f64]) -> Vec<f64> {
        inputs.iter().map(|&x| self.process(x)).collect()
    }
}
