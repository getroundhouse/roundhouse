use image::RgbaImage;

pub struct Picture {
    pub image: RgbaImage,
    /// Whether it came out the same drawn twice. One that changes from one frame to the next, such as by moving, can't
    /// match from run to run.
    pub settled: bool,
}
