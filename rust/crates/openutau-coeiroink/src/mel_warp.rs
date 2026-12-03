//! C# `CoeiroinkMelWarp`: the model's mel frames stretched per token to the allocated frames,
//! sustained vowels keeping their onset and release.

pub const EDGE_FRAMES: i32 = 3;

/// `SourceIndexes`: the fractional source frame of each output frame of one token.
pub fn source_indexes(source: i32, output: i32, sustain: bool) -> Vec<f64> {
    let mut result = vec![0.0; output.max(0) as usize];
    if source <= 0 || output <= 0 {
        return result;
    }
    if output == source {
        return (0..output).map(|i| i as f64).collect();
    }
    let head = EDGE_FRAMES.min(1.max(source / 3));
    let tail = head;
    let source_middle = source - head - tail;
    let output_middle = output - head - tail;
    if !sustain || output < source || source_middle < 1 || output_middle < 1 {
        for (i, r) in result.iter_mut().enumerate() {
            *r = if output == 1 { 0.0 } else { i as f64 * (source as f64 - 1.0) / (output - 1) as f64 };
        }
        return result;
    }
    for i in 0..head {
        result[i as usize] = i as f64;
    }
    for i in 0..output_middle {
        let step = if output_middle == 1 { 0.0 } else { i as f64 * (source_middle as f64 - 1.0) / (output_middle - 1) as f64 };
        result[(head + i) as usize] = head as f64 + step;
    }
    for i in 0..tail {
        result[(head + output_middle + i) as usize] = (source - tail + i) as f64;
    }
    result
}

fn interpolate(mel: &[Vec<f32>], start: i32, count: i32, position: f64) -> Vec<f32> {
    let last = mel.len() as i32 - 1;
    let lower = (start + position.floor() as i32).clamp(0, last);
    let upper = (lower + 1).min(start + count - 1).clamp(0, last);
    let fraction = position - position.floor();
    let (a, b) = (&mel[lower as usize], &mel[upper as usize]);
    a.iter().zip(b).map(|(&a, &b)| (a as f64 * (1.0 - fraction) + b as f64 * fraction) as f32).collect()
}

/// `Warp`: rows of the output frames of every token. Fails, like `Math.Clamp`, when rows are
/// needed from an empty mel.
pub fn warp(mel: &[Vec<f32>], model: &[i32], output: &[i32], sustain: &[bool]) -> anyhow::Result<Vec<Vec<f32>>> {
    let mut result = Vec::with_capacity(output.iter().sum::<i32>().max(0) as usize);
    let mut source_start = 0;
    for (token, &source) in model.iter().enumerate() {
        for index in source_indexes(source, output[token], sustain[token]) {
            anyhow::ensure!(!mel.is_empty(), "'0' cannot be greater than -1.");
            result.push(interpolate(mel, source_start, source, index));
        }
        source_start += source;
    }
    Ok(result)
}

/// `OutputPositions`: where each model frame lands in the output frames.
pub fn output_positions(model: &[i32], output: &[i32]) -> Vec<f64> {
    let mut result = Vec::with_capacity(model.iter().sum::<i32>().max(0) as usize);
    let mut output_start = 0;
    for (token, &source) in model.iter().enumerate() {
        for j in 0..source {
            result.push(output_start as f64 + (j as f64 + 0.5) * output[token] as f64 / source as f64 - 0.5);
        }
        output_start += output[token];
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sustained_vowels_keep_their_edges() {
        let expected = [0.0, 1.0, 2.0, 3.0, 3.4, 3.8, 4.2, 4.6, 5.0, 6.0, 7.0, 8.0];
        let indexes = source_indexes(9, 12, true);
        assert_eq!(indexes.len(), expected.len());
        assert!(indexes.iter().zip(expected).all(|(a, b)| (a - b).abs() < 1e-9), "{indexes:?}");
        assert_eq!(source_indexes(3, 5, false), vec![0.0, 0.5, 1.0, 1.5, 2.0]);
        assert_eq!(source_indexes(4, 4, true), vec![0.0, 1.0, 2.0, 3.0]);
        assert_eq!(source_indexes(4, 1, true), vec![0.0]);
        assert!(source_indexes(0, 3, true).iter().all(|&i| i == 0.0));
    }

    #[test]
    fn warp_interpolates_within_each_token() {
        let mel = vec![vec![0.0], vec![2.0], vec![10.0]];

        let warped = warp(&mel, &[2, 1], &[3, 2], &[false, false]).unwrap();

        assert!(warp(&[], &[1], &[1], &[true]).is_err());

        assert_eq!(warped, vec![vec![0.0], vec![1.0], vec![2.0], vec![10.0], vec![10.0]]);
        assert_eq!(output_positions(&[2, 1], &[3, 2]), vec![0.25, 1.75, 3.5]);
    }
}
