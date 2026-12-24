//! The few vector operations the network is made of. All of them walk their slices with
//! iterators, so a wrong length shortens the work instead of panicking; the lengths
//! themselves are fixed when the model is read ([`crate::model`]).
//!
//! Matrices are stored one input after the other (all weights of input 0, then of input 1,
//! ...): `out += weight * x` over whole outputs is a loop the compiler turns into vector
//! instructions, while a sum along a row has to be computed in order.

/// `a * b + c`. Where the processor always has a fused instruction (every iPhone) it is used;
/// elsewhere it would be a slow library call.
#[inline(always)]
fn madd(a: f32, b: f32, c: f32) -> f32 {
    #[cfg(target_arch = "aarch64")]
    {
        a.mul_add(b, c)
    }
    #[cfg(not(target_arch = "aarch64"))]
    {
        a * b + c
    }
}

/// `out += w * x`, `w` holding `out.len()` weights for each input.
#[inline]
pub(crate) fn add_product(w: &[f32], x: &[f32], out: &mut [f32]) {
    let n = out.len().max(1);
    let mut columns = w.chunks_exact(n);
    let (fours, rest) = x.as_chunks::<4>();
    for &[a, b, c, d] in fours {
        let (Some(wa), Some(wb), Some(wc), Some(wd)) = (
            columns.next(),
            columns.next(),
            columns.next(),
            columns.next(),
        ) else {
            return;
        };
        for ((((o, &wa), &wb), &wc), &wd) in out.iter_mut().zip(wa).zip(wb).zip(wc).zip(wd) {
            *o = madd(wd, d, madd(wc, c, madd(wb, b, madd(wa, a, *o))));
        }
    }
    for (&a, column) in rest.iter().zip(columns) {
        for (o, &w) in out.iter_mut().zip(column) {
            *o = madd(w, a, *o);
        }
    }
}

/// `out = w * x + bias`.
#[inline]
pub(crate) fn affine(w: &[f32], bias: &[f32], x: &[f32], out: &mut [f32]) {
    out.copy_from_slice(bias);
    add_product(w, x, out);
}

/// The sum of products, eight running sums at a time.
#[inline]
pub(crate) fn dot(a: &[f32], b: &[f32]) -> f32 {
    let mut sums = [0.0f32; 8];
    let ((xs, x_rest), (ys, y_rest)) = (a.as_chunks::<8>(), b.as_chunks::<8>());
    for (x, y) in xs.iter().zip(ys) {
        for ((s, &x), &y) in sums.iter_mut().zip(x).zip(y) {
            *s = madd(x, y, *s);
        }
    }
    let rest: f32 = x_rest.iter().zip(y_rest).map(|(x, y)| x * y).sum();
    sums.iter().sum::<f32>() + rest
}

/// The network's layer normalisations add this to the variance.
const EPSILON: f32 = 1e-5;

/// Layer normalisation over all of `x`, then `scale` and `shift` per element, in place.
#[inline]
pub(crate) fn normalise(x: &mut [f32], scale: &[f32], shift: &[f32]) {
    let n = x.len().max(1) as f32;
    let mean = x.iter().sum::<f32>() / n;
    let mut var = 0.0f32;
    for v in x.iter() {
        var += (v - mean) * (v - mean);
    }
    let inv = 1.0 / (var / n + EPSILON).sqrt();
    for ((v, &g), &b) in x.iter_mut().zip(scale).zip(shift) {
        *v = (*v - mean) * inv * g + b;
    }
}

/// The logistic function.
#[inline]
pub(crate) fn sigmoid(x: f32) -> f32 {
    1.0 / (1.0 + (-x).exp())
}

/// `x * sigmoid(x)`, in place.
#[inline]
pub(crate) fn silu(x: &mut [f32]) {
    for v in x {
        *v *= sigmoid(*v);
    }
}

/// Negative values become zero, in place.
#[inline]
pub(crate) fn relu(x: &mut [f32]) {
    for v in x {
        *v = v.max(0.0);
    }
}

/// Weights that sum to one, in place. Entries of minus infinity get none.
#[inline]
pub(crate) fn softmax(x: &mut [f32]) {
    let top = x.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    if !top.is_finite() {
        x.fill(0.0);
        return;
    }
    let mut sum = 0.0f32;
    for v in x.iter_mut() {
        *v = (*v - top).exp();
        sum += *v;
    }
    for v in x {
        *v /= sum;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_product_equals_the_sum_written_out() {
        // 7 inputs (one block of four and a rest of three), 5 outputs.
        let w: Vec<f32> = (0..35).map(|i| (i as f32 * 0.37).sin()).collect();
        let x: Vec<f32> = (0..7).map(|i| i as f32 - 3.0).collect();
        let mut out = [1.0f32; 5];
        add_product(&w, &x, &mut out);
        for (o, got) in out.iter().enumerate() {
            let want: f32 = 1.0 + (0..7).map(|i| w[i * 5 + o] * x[i]).sum::<f32>();
            assert!((got - want).abs() < 1e-5, "{got} {want}");
        }
        let d = dot(&w[..11], &w[11..22]);
        let want: f32 = (0..11).map(|i| w[i] * w[11 + i]).sum();
        assert!((d - want).abs() < 1e-5);
    }

    #[test]
    fn a_normalised_vector_has_no_mean_and_unit_size() {
        let mut x = [1.0f32, 2.0, 3.0, 10.0];
        normalise(&mut x, &[1.0; 4], &[0.0; 4]);
        assert!(x.iter().sum::<f32>().abs() < 1e-5);
        assert!((x.iter().map(|v| v * v).sum::<f32>() / 4.0 - 1.0).abs() < 1e-4);
    }

    #[test]
    fn softmax_sums_to_one_and_skips_what_is_masked() {
        let mut x = [1.0f32, f32::NEG_INFINITY, 2.0, 500.0];
        softmax(&mut x);
        assert!((x.iter().sum::<f32>() - 1.0).abs() < 1e-6);
        assert_eq!(x[1], 0.0);
        let mut none = [f32::NEG_INFINITY; 3];
        softmax(&mut none);
        assert_eq!(none, [0.0; 3]);
    }
}
