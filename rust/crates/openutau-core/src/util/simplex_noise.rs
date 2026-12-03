//! Port of OpenUtau.Core/ThirdParty/SimplexNoise.cs (1D only; BSD 3-Clause, Benjamin Ward 2019).

const PERM_ORIGINAL: [u8; 256] = [
    151, 160, 137, 91, 90, 15, 131, 13, 201, 95, 96, 53, 194, 233, 7, 225, 140, 36, 103, 30, 69, 142, 8, 99, 37, 240,
    21, 10, 23, 190, 6, 148, 247, 120, 234, 75, 0, 26, 197, 62, 94, 252, 219, 203, 117, 35, 11, 32, 57, 177, 33, 88,
    237, 149, 56, 87, 174, 20, 125, 136, 171, 168, 68, 175, 74, 165, 71, 134, 139, 48, 27, 166, 77, 146, 158, 231, 83,
    111, 229, 122, 60, 211, 133, 230, 220, 105, 92, 41, 55, 46, 245, 40, 244, 102, 143, 54, 65, 25, 63, 161, 1, 216, 80,
    73, 209, 76, 132, 187, 208, 89, 18, 169, 200, 196, 135, 130, 116, 188, 159, 86, 164, 100, 109, 198, 173, 186, 3, 64,
    52, 217, 226, 250, 124, 123, 5, 202, 38, 147, 118, 126, 255, 82, 85, 212, 207, 206, 59, 227, 47, 16, 58, 17, 182,
    189, 28, 42, 223, 183, 170, 213, 119, 248, 152, 2, 44, 154, 163, 70, 221, 153, 101, 155, 167, 43, 172, 9, 129, 22,
    39, 253, 19, 98, 108, 110, 79, 113, 224, 232, 178, 185, 112, 104, 218, 246, 97, 228, 251, 34, 242, 193, 238, 210,
    144, 12, 191, 179, 162, 241, 81, 51, 145, 235, 249, 14, 239, 107, 49, 192, 214, 31, 181, 199, 106, 157, 184, 84, 204,
    176, 115, 121, 50, 45, 127, 4, 150, 254, 138, 236, 205, 93, 222, 114, 67, 29, 24, 72, 243, 141, 128, 195, 78, 66,
    215, 61, 156, 180,
];

/// Noise state after `Noise.Seed = seed`.
pub struct SimplexNoise {
    perm: [u8; 256],
}

impl SimplexNoise {
    pub fn new(seed: i32) -> Self {
        let mut perm = PERM_ORIGINAL;
        if seed != 0 {
            DotNetRandom::new(seed).next_bytes(&mut perm);
        }
        SimplexNoise { perm }
    }

    /// `Noise.Calc1D(width, scale)`: values in `[0, 256]`.
    pub fn calc_1d(&self, width: usize, scale: f32) -> Vec<f32> {
        (0..width).map(|i| self.generate(i as f32 * scale) * 128.0 + 128.0).collect()
    }

    /// `Noise.Generate(float x)`.
    pub fn generate(&self, x: f32) -> f32 {
        let i0 = fast_floor(x);
        let i1 = i0.wrapping_add(1);
        let x0 = x - i0 as f32;
        let x1 = x0 - 1.0;

        let mut t0 = 1.0 - x0 * x0;
        t0 *= t0;
        let n0 = t0 * t0 * grad(self.perm[(i0 & 0xff) as usize], x0);

        let mut t1 = 1.0 - x1 * x1;
        t1 *= t1;
        let n1 = t1 * t1 * grad(self.perm[(i1 & 0xff) as usize], x1);
        0.395 * (n0 + n1)
    }
}

fn fast_floor(x: f32) -> i32 {
    if x > 0.0 {
        x as i32
    } else {
        (x as i32).wrapping_sub(1)
    }
}

fn grad(hash: u8, x: f32) -> f32 {
    let h = hash & 15;
    let mut grad = 1.0 + (h & 7) as f32;
    if h & 8 != 0 {
        grad = -grad;
    }
    grad * x
}

/// .NET `new Random(seed)` (the seeded, Knuth subtractive generator).
pub struct DotNetRandom {
    seed_array: [i32; 56],
    inext: usize,
    inextp: usize,
}

impl DotNetRandom {
    const MBIG: i32 = i32::MAX;
    const MSEED: i32 = 161_803_398;

    pub fn new(seed: i32) -> Self {
        let mut seed_array = [0i32; 56];
        let subtraction = if seed == i32::MIN { i32::MAX } else { seed.abs() };
        let mut mj = Self::MSEED - subtraction;
        seed_array[55] = mj;
        let mut mk = 1i32;
        let mut ii = 0usize;
        for _ in 1..55 {
            ii += 21;
            if ii >= 55 {
                ii -= 55;
            }
            seed_array[ii] = mk;
            mk = mj.wrapping_sub(mk);
            if mk < 0 {
                mk = mk.wrapping_add(Self::MBIG);
            }
            mj = seed_array[ii];
        }
        for _ in 1..5 {
            for i in 1..56 {
                let mut n = i + 30;
                if n >= 55 {
                    n -= 55;
                }
                seed_array[i] = seed_array[i].wrapping_sub(seed_array[1 + n]);
                if seed_array[i] < 0 {
                    seed_array[i] = seed_array[i].wrapping_add(Self::MBIG);
                }
            }
        }
        DotNetRandom { seed_array, inext: 0, inextp: 21 }
    }

    fn internal_sample(&mut self) -> i32 {
        let mut inext = self.inext + 1;
        if inext >= 56 {
            inext = 1;
        }
        let mut inextp = self.inextp + 1;
        if inextp >= 56 {
            inextp = 1;
        }
        let mut ret = self.seed_array[inext].wrapping_sub(self.seed_array[inextp]);
        if ret == Self::MBIG {
            ret -= 1;
        }
        if ret < 0 {
            ret = ret.wrapping_add(Self::MBIG);
        }
        self.seed_array[inext] = ret;
        self.inext = inext;
        self.inextp = inextp;
        ret
    }

    /// `Next()`: a value in `[0, int.MaxValue)`.
    pub fn next(&mut self) -> i32 {
        self.internal_sample()
    }

    pub fn next_bytes(&mut self, buffer: &mut [u8]) {
        for b in buffer {
            *b = self.internal_sample() as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const XS: [f32; 6] = [0.0, 0.3, 1.7, -2.25, 13.9, 300.5];

    fn values(seed: i32) -> Vec<f32> {
        let noise = SimplexNoise::new(seed);
        XS.iter().map(|&x| noise.generate(x)).collect()
    }

    #[test]
    fn seeded_random_bytes_match_dotnet() {
        let mut bytes = [0u8; 8];
        DotNetRandom::new(12345).next_bytes(&mut bytes);
        assert_eq!(bytes, [223, 158, 2, 245, 173, 242, 71, 60]);
    }

    #[test]
    fn noise_matches_csharp_for_several_seeds() {
        let cases: [(i32, [f32; 6]); 5] = [
            (0, [0.0, 0.63138485, 0.18122841, 0.316289, -0.30447602, 0.12498047]),
            (1, [0.0, 0.5501235, -0.5501235, -0.69708437, -0.15409121, -0.24996094]),
            (12345, [-0.0, -0.51915014, -0.37472433, 0.27256754, 0.18786521, -0.43743166]),
            (-7, [0.0, -0.3998684, -0.3314835, 0.66452384, -0.07449747, -0.12498047]),
            (i32::MIN, [-0.0, -0.1502551, 0.31277776, 0.21768518, 0.15084814, -0.7498828]),
        ];
        for (seed, expected) in cases {
            assert_eq!(values(seed), expected, "seed {seed}");
        }
    }
}
