use anyhow::{Context, Result};
use clap::{Parser, Subcommand, ValueEnum};
use image::{DynamicImage, GenericImageView, ImageBuffer, Rgba};
use template_matching::{find_extremes, match_template, MatchTemplateMethod};
use rayon::prelude::*;
use std::path::PathBuf;
use std::time::Instant;
use std::fs;

#[derive(Copy, Clone, PartialEq, Eq, ValueEnum, Debug)]
enum DiffAlgorithm {
    Pixel,
    Ssim,
    Hybrid,
}

#[derive(Copy, Clone, PartialEq, Eq, ValueEnum, Debug)]
enum MatchAlgorithm {
    Ssd,
    Sad,
    RgbExact,
    RgbTolerant,
}

#[derive(Copy, Clone, PartialEq, Eq, ValueEnum, Debug)]
enum OverlapMethod {
    Exact,
    Ssim,
    Histogram,
    RowWise,
}

#[derive(Parser)]
#[clap(name = "pic-ops")]
#[clap(about = "图片操作工具集 - 图片比对、模板匹配、图片拼接", long_about = None)]
struct Cli {
    #[clap(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    #[clap(about = "比对两张图片，找出差异区域")]
    Diff {
        #[clap(help = "第一张图片路径")]
        image1: PathBuf,
        #[clap(help = "第二张图片路径")]
        image2: PathBuf,
        #[clap(short, long, help = "输出差异图片路径")]
        output: Option<PathBuf>,
        #[clap(short, long, default_value_t = 10, help = "差异阈值 (0-255)")]
        threshold: u8,
        #[clap(short, long, value_enum, default_value_t = DiffAlgorithm::Pixel, help = "比对算法")]
        algorithm: DiffAlgorithm,
        #[clap(long, help = "生成热力图形式的差异图")]
        heatmap: bool,
    },
    #[clap(about = "通过小图片在大图片中定位 - 模板匹配")]
    Find {
        #[clap(help = "大图片路径")]
        image: PathBuf,
        #[clap(help = "小图片(模板)路径")]
        template: PathBuf,
        #[clap(short, long, help = "输出结果图片路径")]
        output: Option<PathBuf>,
        #[clap(short, long, default_value_t = 0.9, help = "匹配阈值 (0.0-1.0)")]
        threshold: f32,
        #[clap(short, long, value_enum, default_value_t = MatchAlgorithm::Ssd, help = "匹配算法")]
        algorithm: MatchAlgorithm,
    },
    #[clap(about = "垂直拼接多张图片（支持滚动截屏自动去重）")]
    Concat {
        #[clap(help = "图片路径列表(用逗号分隔)")]
        images: Vec<PathBuf>,
        #[clap(short, long, help = "输出图片路径")]
        output: PathBuf,
        #[clap(short, long, default_value_t = true, help = "自动检测并处理重叠部分（默认启用）")]
        auto_overlap: bool,
        #[clap(short, long, value_enum, default_value_t = OverlapMethod::RowWise, help = "重叠检测方法（RowWise适合滚动截屏）")]
        method: OverlapMethod,
        #[clap(long, default_value_t = 0.85, help = "重叠检测阈值 (0.0-1.0)，值越高越严格")]
        overlap_threshold: f64,
        #[clap(long, default_value_t = 15, help = "最小检测重叠高度（像素）")]
        min_overlap: u32,
    },
}

fn main() -> Result<()> {
    env_logger::init();
    let cli = Cli::parse();

    let start = Instant::now();

    match cli.command {
        Commands::Diff {
            image1,
            image2,
            output,
            threshold,
            algorithm,
            heatmap,
        } => cmd_diff(&image1, &image2, output.as_ref(), threshold, algorithm, heatmap)?,
        Commands::Find {
            image,
            template,
            output,
            threshold,
            algorithm,
        } => cmd_find(&image, &template, output.as_ref(), threshold, algorithm)?,
        Commands::Concat {
            images,
            output,
            auto_overlap,
            method,
            overlap_threshold,
            min_overlap,
        } => cmd_concat(&images, &output, auto_overlap, method, overlap_threshold, min_overlap)?,
    }

    let duration = start.elapsed();
    println!("\n总耗时: {:?}", duration);

    Ok(())
}

fn cmd_diff(
    image1: &PathBuf,
    image2: &PathBuf,
    output: Option<&PathBuf>,
    threshold: u8,
    algorithm: DiffAlgorithm,
    heatmap: bool,
) -> Result<()> {
    println!("正在比对图片...");
    println!("  图片1: {}", image1.display());
    println!("  图片2: {}", image2.display());
    println!("  比对算法: {:?}", algorithm);

    let img1 = image::open(image1).context("无法打开第一张图片")?;
    let img2 = image::open(image2).context("无法打开第二张图片")?;

    let (w1, h1) = img1.dimensions();
    let (w2, h2) = img2.dimensions();

    let width = w1.max(w2);
    let height = h1.max(h2);

    println!("  图片1尺寸: {}x{}", w1, h1);
    println!("  图片2尺寸: {}x{}", w2, h2);
    println!("  差异阈值: {}", threshold);

    match algorithm {
        DiffAlgorithm::Pixel => diff_pixel(&img1, &img2, output, threshold, heatmap, width, height),
        DiffAlgorithm::Ssim => diff_ssim(&img1, &img2, output, threshold, heatmap),
        DiffAlgorithm::Hybrid => diff_hybrid(&img1, &img2, output, threshold, heatmap, width, height),
    }
}

fn diff_pixel(
    img1: &DynamicImage,
    img2: &DynamicImage,
    output: Option<&PathBuf>,
    threshold: u8,
    heatmap: bool,
    width: u32,
    height: u32,
) -> Result<()> {
    println!("  使用像素级比对算法");

    let (w1, h1) = img1.dimensions();
    let (w2, h2) = img2.dimensions();

    let mut diff_count: u32 = 0;
    let total_pixels = (width * height) as u64;

    let mut diff_img = ImageBuffer::new(width, height);
    let mut diff_values: Vec<Vec<u8>> = Vec::new();

    if heatmap {
        diff_values = (0..height).map(|_| vec![0; width as usize]).collect();
    }

    for y in 0..height {
        for x in 0..width {
            let pixel1: Rgba<u8> = if x < w1 && y < h1 {
                img1.get_pixel(x, y)
            } else {
                Rgba([0, 0, 0, 255])
            };

            let pixel2: Rgba<u8> = if x < w2 && y < h2 {
                img2.get_pixel(x, y)
            } else {
                Rgba([0, 0, 0, 255])
            };

            let diff_r = (pixel1[0] as i32 - pixel2[0] as i32).unsigned_abs() as u8;
            let diff_g = (pixel1[1] as i32 - pixel2[1] as i32).unsigned_abs() as u8;
            let diff_b = (pixel1[2] as i32 - pixel2[2] as i32).unsigned_abs() as u8;

            let max_diff = diff_r.max(diff_g).max(diff_b);
            let avg_diff = ((diff_r as u16 + diff_g as u16 + diff_b as u16) / 3) as u8;

            if max_diff > threshold {
                if heatmap {
                    diff_values[y as usize][x as usize] = avg_diff;
                } else {
                    diff_img.put_pixel(x, y, Rgba([255, 0, 0, 255]));
                }
                diff_count += 1;
            } else if !heatmap {
                let avg_r = ((pixel1[0] as u16 + pixel2[0] as u16) / 2) as u8;
                let avg_g = ((pixel1[1] as u16 + pixel2[1] as u16) / 2) as u8;
                let avg_b = ((pixel1[2] as u16 + pixel2[2] as u16) / 2) as u8;
                diff_img.put_pixel(x, y, Rgba([avg_r, avg_g, avg_b, 255]));
            }
        }
    }

    if heatmap {
        for y in 0..height {
            for x in 0..width {
                let value = diff_values[y as usize][x as usize];
                if value == 0 {
                    let pixel1: Rgba<u8> = if x < w1 && y < h1 {
                        img1.get_pixel(x, y)
                    } else {
                        Rgba([0, 0, 0, 255])
                    };
                    let pixel2: Rgba<u8> = if x < w2 && y < h2 {
                        img2.get_pixel(x, y)
                    } else {
                        Rgba([0, 0, 0, 255])
                    };
                    let avg_r = ((pixel1[0] as u16 + pixel2[0] as u16) / 2) as u8;
                    let avg_g = ((pixel1[1] as u16 + pixel2[1] as u16) / 2) as u8;
                    let avg_b = ((pixel1[2] as u16 + pixel2[2] as u16) / 2) as u8;
                    diff_img.put_pixel(x, y, Rgba([avg_r, avg_g, avg_b, 255]));
                } else {
                    let (r, g, b) = value_to_heatmap(value);
                    diff_img.put_pixel(x, y, Rgba([r, g, b, 255]));
                }
            }
        }
    }

    let diff_percentage = (diff_count as f64 / total_pixels as f64) * 100.0;
    println!("\n比对完成!");
    println!("  差异像素数: {}", diff_count);
    println!("  差异比例: {:.2}%", diff_percentage);

    if let Some(output_path) = output {
        let diff_image = DynamicImage::ImageRgba8(diff_img);
        diff_image.save(output_path).context("无法保存差异图片")?;
        println!("  差异图片已保存: {}", output_path.display());
    }

    Ok(())
}

fn value_to_heatmap(value: u8) -> (u8, u8, u8) {
    let normalized = value as f32 / 255.0;
    
    if normalized < 0.25 {
        let t = normalized / 0.25;
        (0, (t * 255.0) as u8, 255)
    } else if normalized < 0.5 {
        let t = (normalized - 0.25) / 0.25;
        (0, 255, ((1.0 - t) * 255.0) as u8)
    } else if normalized < 0.75 {
        let t = (normalized - 0.5) / 0.25;
        ((t * 255.0) as u8, 255, 0)
    } else {
        let t = (normalized - 0.75) / 0.25;
        (255, ((1.0 - t) * 255.0) as u8, 0)
    }
}

fn diff_ssim(
    img1: &DynamicImage,
    img2: &DynamicImage,
    output: Option<&PathBuf>,
    _threshold: u8,
    heatmap: bool,
) -> Result<()> {
    println!("  使用SSIM结构相似性比对算法");

    let (w1, h1) = img1.dimensions();
    let (w2, h2) = img2.dimensions();

    if w1 != w2 || h1 != h2 {
        println!("  警告: 图片尺寸不同，SSIM算法可能不准确");
        println!("  建议先调整图片尺寸后再使用SSIM算法");
    }

    let gray1 = img1.to_luma8();
    let gray2 = img2.to_luma8();

    let width = w1.min(w2);
    let height = h1.min(h2);

    let window_size = 8u32;
    let k1 = 0.01f64;
    let k2 = 0.03f64;
    let l = 255.0f64;
    let c1 = (k1 * l).powi(2);
    let c2 = (k2 * l).powi(2);

    println!("  计算SSIM相似性...");

    let mut ssim_scores = Vec::new();
    let mut ssim_map: Vec<Vec<f64>> = if heatmap || output.is_some() {
        (0..height).map(|_| vec![1.0; width as usize]).collect()
    } else {
        Vec::new()
    };

    let mut y = 0u32;
    while y < height {
        let mut x = 0u32;
        while x < width {
            let window_width = window_size.min(width - x);
            let window_height = window_size.min(height - y);

            let mut mean1 = 0.0;
            let mut mean2 = 0.0;
            let mut var1 = 0.0;
            let mut var2 = 0.0;
            let mut covar = 0.0;
            let count = (window_width * window_height) as f64;

            let mut wy = 0u32;
            while wy < window_height {
                let mut wx = 0u32;
                while wx < window_width {
                    let p1 = gray1.get_pixel(x + wx, y + wy)[0] as f64;
                    let p2 = gray2.get_pixel(x + wx, y + wy)[0] as f64;
                    mean1 += p1;
                    mean2 += p2;
                    wx += 1;
                }
                wy += 1;
            }
            mean1 /= count;
            mean2 /= count;

            let mut wy = 0u32;
            while wy < window_height {
                let mut wx = 0u32;
                while wx < window_width {
                    let p1 = gray1.get_pixel(x + wx, y + wy)[0] as f64;
                    let p2 = gray2.get_pixel(x + wx, y + wy)[0] as f64;
                    let diff1 = p1 - mean1;
                    let diff2 = p2 - mean2;
                    var1 += diff1 * diff1;
                    var2 += diff2 * diff2;
                    covar += diff1 * diff2;
                    wx += 1;
                }
                wy += 1;
            }
            var1 /= count;
            var2 /= count;
            covar /= count;

            let numerator = (2.0 * mean1 * mean2 + c1) * (2.0 * covar + c2);
            let denominator = (mean1 * mean1 + mean2 * mean2 + c1) * (var1 + var2 + c2);
            let ssim = if denominator > 0.0 { numerator / denominator } else { 1.0 };

            ssim_scores.push(ssim);

            if heatmap || output.is_some() {
                let mut wy = 0u32;
                while wy < window_height {
                    let mut wx = 0u32;
                    while wx < window_width {
                        if (y + wy) < height && (x + wx) < width {
                            ssim_map[(y + wy) as usize][(x + wx) as usize] = ssim;
                        }
                        wx += 1;
                    }
                    wy += 1;
                }
            }

            x += window_size;
        }
        y += window_size;
    }

    let avg_ssim: f64 = ssim_scores.iter().sum::<f64>() / ssim_scores.len() as f64;
    let similarity = avg_ssim * 100.0;
    let diff_percentage = 100.0 - similarity;

    println!("\n比对完成!");
    println!("  SSIM相似度: {:.4} ({:.2}%)", avg_ssim, similarity);
    println!("  差异比例: {:.2}%", diff_percentage);

    if let Some(output_path) = output {
        println!("  生成差异图片...");
        let mut diff_img = ImageBuffer::new(width, height);

        for y in 0..height {
            for x in 0..width {
                let ssim_val = ssim_map[y as usize][x as usize];
                let pixel1 = img1.get_pixel(x, y);
                let pixel2 = img2.get_pixel(x, y);

                if ssim_val < 0.9 {
                    if heatmap {
                        let diff_value = ((1.0 - ssim_val) * 255.0) as u8;
                        let (r, g, b) = value_to_heatmap(diff_value);
                        diff_img.put_pixel(x, y, Rgba([r, g, b, 255]));
                    } else {
                        diff_img.put_pixel(x, y, Rgba([255, 0, 0, 255]));
                    }
                } else {
                    let avg_r = ((pixel1[0] as u16 + pixel2[0] as u16) / 2) as u8;
                    let avg_g = ((pixel1[1] as u16 + pixel2[1] as u16) / 2) as u8;
                    let avg_b = ((pixel1[2] as u16 + pixel2[2] as u16) / 2) as u8;
                    diff_img.put_pixel(x, y, Rgba([avg_r, avg_g, avg_b, 255]));
                }
            }
        }

        let diff_image = DynamicImage::ImageRgba8(diff_img);
        diff_image.save(output_path).context("无法保存差异图片")?;
        println!("  差异图片已保存: {}", output_path.display());
    }

    Ok(())
}

fn diff_hybrid(
    img1: &DynamicImage,
    img2: &DynamicImage,
    output: Option<&PathBuf>,
    threshold: u8,
    heatmap: bool,
    width: u32,
    height: u32,
) -> Result<()> {
    println!("  使用混合比对算法 (像素级 + SSIM)");

    let (w1, h1) = img1.dimensions();
    let (w2, h2) = img2.dimensions();

    let gray1 = img1.to_luma8();
    let gray2 = img2.to_luma8();

    let common_width = w1.min(w2);
    let common_height = h1.min(h2);

    let mut diff_count: u32 = 0;
    let total_pixels = (width * height) as u64;

    let mut diff_img = ImageBuffer::new(width, height);
    let mut diff_values: Vec<Vec<f64>> = Vec::new();

    if heatmap {
        diff_values = (0..height).map(|_| vec![0.0; width as usize]).collect();
    }

    let window_size = 4u32;
    let k1 = 0.01f64;
    let k2 = 0.03f64;
    let l = 255.0f64;
    let c1 = (k1 * l).powi(2);
    let c2 = (k2 * l).powi(2);

    for y in 0..height {
        for x in 0..width {
            let in_bounds = x < common_width && y < common_height;

            let pixel1: Rgba<u8> = if x < w1 && y < h1 {
                img1.get_pixel(x, y)
            } else {
                Rgba([0, 0, 0, 255])
            };

            let pixel2: Rgba<u8> = if x < w2 && y < h2 {
                img2.get_pixel(x, y)
            } else {
                Rgba([0, 0, 0, 255])
            };

            let diff_r = (pixel1[0] as i32 - pixel2[0] as i32).unsigned_abs() as u8;
            let diff_g = (pixel1[1] as i32 - pixel2[1] as i32).unsigned_abs() as u8;
            let diff_b = (pixel1[2] as i32 - pixel2[2] as i32).unsigned_abs() as u8;
            let max_diff = diff_r.max(diff_g).max(diff_b);

            let mut is_diff = false;
            let mut diff_score = 0.0;

            if max_diff > threshold {
                is_diff = true;
                diff_score = max_diff as f64 / 255.0;
            } else if in_bounds && max_diff > threshold / 2 {
                let win_w = window_size.min(common_width - x);
                let win_h = window_size.min(common_height - y);

                if win_w > 0 && win_h > 0 {
                    let mut mean1 = 0.0;
                    let mut mean2 = 0.0;
                    let count = (win_w * win_h) as f64;

                    let mut wy = 0u32;
                    while wy < win_h {
                        let mut wx = 0u32;
                        while wx < win_w {
                            let p1 = gray1.get_pixel(x + wx, y + wy)[0] as f64;
                            let p2 = gray2.get_pixel(x + wx, y + wy)[0] as f64;
                            mean1 += p1;
                            mean2 += p2;
                            wx += 1;
                        }
                        wy += 1;
                    }
                    mean1 /= count;
                    mean2 /= count;

                    let mut var1 = 0.0;
                    let mut var2 = 0.0;
                    let mut covar = 0.0;

                    let mut wy = 0u32;
                    while wy < win_h {
                        let mut wx = 0u32;
                        while wx < win_w {
                            let p1 = gray1.get_pixel(x + wx, y + wy)[0] as f64;
                            let p2 = gray2.get_pixel(x + wx, y + wy)[0] as f64;
                            let d1 = p1 - mean1;
                            let d2 = p2 - mean2;
                            var1 += d1 * d1;
                            var2 += d2 * d2;
                            covar += d1 * d2;
                            wx += 1;
                        }
                        wy += 1;
                    }
                    var1 /= count;
                    var2 /= count;
                    covar /= count;

                    let numerator = (2.0 * mean1 * mean2 + c1) * (2.0 * covar + c2);
                    let denominator = (mean1 * mean1 + mean2 * mean2 + c1) * (var1 + var2 + c2);
                    let ssim = if denominator > 0.0 { numerator / denominator } else { 1.0 };

                    if ssim < 0.85 {
                        is_diff = true;
                        diff_score = 1.0 - ssim;
                    }
                }
            }

            if is_diff {
                diff_count += 1;
                if heatmap {
                    diff_values[y as usize][x as usize] = diff_score;
                } else {
                    diff_img.put_pixel(x, y, Rgba([255, 0, 0, 255]));
                }
            } else if !heatmap {
                let avg_r = ((pixel1[0] as u16 + pixel2[0] as u16) / 2) as u8;
                let avg_g = ((pixel1[1] as u16 + pixel2[1] as u16) / 2) as u8;
                let avg_b = ((pixel1[2] as u16 + pixel2[2] as u16) / 2) as u8;
                diff_img.put_pixel(x, y, Rgba([avg_r, avg_g, avg_b, 255]));
            }
        }
    }

    if heatmap {
        for y in 0..height {
            for x in 0..width {
                let score = diff_values[y as usize][x as usize];
                if score == 0.0 {
                    let pixel1: Rgba<u8> = if x < w1 && y < h1 {
                        img1.get_pixel(x, y)
                    } else {
                        Rgba([0, 0, 0, 255])
                    };
                    let pixel2: Rgba<u8> = if x < w2 && y < h2 {
                        img2.get_pixel(x, y)
                    } else {
                        Rgba([0, 0, 0, 255])
                    };
                    let avg_r = ((pixel1[0] as u16 + pixel2[0] as u16) / 2) as u8;
                    let avg_g = ((pixel1[1] as u16 + pixel2[1] as u16) / 2) as u8;
                    let avg_b = ((pixel1[2] as u16 + pixel2[2] as u16) / 2) as u8;
                    diff_img.put_pixel(x, y, Rgba([avg_r, avg_g, avg_b, 255]));
                } else {
                    let diff_value = (score * 255.0) as u8;
                    let (r, g, b) = value_to_heatmap(diff_value);
                    diff_img.put_pixel(x, y, Rgba([r, g, b, 255]));
                }
            }
        }
    }

    let diff_percentage = (diff_count as f64 / total_pixels as f64) * 100.0;
    println!("\n比对完成!");
    println!("  差异像素数: {}", diff_count);
    println!("  差异比例: {:.2}%", diff_percentage);

    if let Some(output_path) = output {
        let diff_image = DynamicImage::ImageRgba8(diff_img);
        diff_image.save(output_path).context("无法保存差异图片")?;
        println!("  差异图片已保存: {}", output_path.display());
    }

    Ok(())
}

fn cmd_find(
    image: &PathBuf,
    template: &PathBuf,
    output: Option<&PathBuf>,
    threshold: f32,
    algorithm: MatchAlgorithm,
) -> Result<()> {
    println!("正在查找模板...");
    println!("  大图片: {}", image.display());
    println!("  模板图片: {}", template.display());
    println!("  匹配算法: {:?}", algorithm);
    println!("  匹配阈值: {}", threshold);

    let img = image::open(image).context("无法打开大图片")?;
    let tmpl = image::open(template).context("无法打开模板图片")?;

    let (img_w, img_h) = img.dimensions();
    let (tmpl_w, tmpl_h) = tmpl.dimensions();

    println!("  大图片尺寸: {}x{}", img_w, img_h);
    println!("  模板尺寸: {}x{}", tmpl_w, tmpl_h);

    if tmpl_w > img_w || tmpl_h > img_h {
        anyhow::bail!("模板图片尺寸大于大图片，无法匹配");
    }

    let img_rgba = img.to_rgba8();
    let tmpl_rgba = tmpl.to_rgba8();

    println!("\n执行模板匹配...");

    let (best_x, best_y, best_score, is_similarity) = match algorithm {
        MatchAlgorithm::Ssd | MatchAlgorithm::Sad => {
            let method = match algorithm {
                MatchAlgorithm::Ssd => MatchTemplateMethod::SumOfSquaredDifferences,
                MatchAlgorithm::Sad => MatchTemplateMethod::SumOfAbsoluteDifferences,
                _ => unreachable!(),
            };

            let img_gray = img.to_luma32f();
            let tmpl_gray = tmpl.to_luma32f();
            let result = match_template(&img_gray, &tmpl_gray, method);
            let extremes = find_extremes(&result);
            
            let (best_x, best_y) = extremes.min_value_location;
            let best_score = extremes.min_value;
            println!("  注意: SSD/SAD算法值越小越好，得分为差异值");
            (best_x, best_y, best_score, false)
        }
        MatchAlgorithm::RgbExact => {
            find_template_rgb_exact(&img_rgba, &tmpl_rgba)
        }
        MatchAlgorithm::RgbTolerant => {
            find_template_rgb_tolerant(&img_rgba, &tmpl_rgba, 30)
        }
    };

    println!("\n匹配结果:");
    println!("  最佳匹配位置: ({}, {})", best_x, best_y);
    println!("  匹配得分: {:.4}", best_score);
    println!("  匹配类型: {}", if is_similarity { "相似度(越高越好)" } else { "差异值(越低越好)" });

    let threshold_met = if is_similarity {
        best_score >= threshold
    } else {
        best_score <= threshold
    };

    if threshold_met {
        println!("  状态: 匹配成功!");
    } else {
        println!("  状态: 未达到阈值要求");
    }

    if let Some(output_path) = output {
        let mut result_img = img_rgba.clone();

        draw_rectangle(&mut result_img, best_x, best_y, tmpl_w, tmpl_h, Rgba([255, 0, 0, 255]));

        let result_image = DynamicImage::ImageRgba8(result_img);
        result_image.save(output_path).context("无法保存结果图片")?;
        println!("  结果图片已保存: {}", output_path.display());
    }

    Ok(())
}

fn find_template_rgb_exact(
    img: &ImageBuffer<Rgba<u8>, Vec<u8>>,
    tmpl: &ImageBuffer<Rgba<u8>, Vec<u8>>,
) -> (u32, u32, f32, bool) {
    let (img_w, img_h) = img.dimensions();
    let (tmpl_w, tmpl_h) = tmpl.dimensions();

    let mut best_x = 0;
    let mut best_y = 0;
    let mut best_score = u32::MAX;

    for y in 0..=img_h - tmpl_h {
        for x in 0..=img_w - tmpl_w {
            let mut diff_count = 0u32;
            
            'template_loop: for ty in 0..tmpl_h {
                for tx in 0..tmpl_w {
                    let p1 = img.get_pixel(x + tx, y + ty);
                    let p2 = tmpl.get_pixel(tx, ty);
                    
                    if p1 != p2 {
                        diff_count += 1;
                        if diff_count > best_score {
                            break 'template_loop;
                        }
                    }
                }
            }
            
            if diff_count < best_score {
                best_score = diff_count;
                best_x = x;
                best_y = y;
                
                if best_score == 0 {
                    return (best_x, best_y, 1.0, true);
                }
            }
        }
    }

    let total_pixels = (tmpl_w * tmpl_h) as f32;
    let similarity = 1.0 - (best_score as f32 / total_pixels);
    
    (best_x, best_y, similarity, true)
}

fn find_template_rgb_tolerant(
    img: &ImageBuffer<Rgba<u8>, Vec<u8>>,
    tmpl: &ImageBuffer<Rgba<u8>, Vec<u8>>,
    tolerance: u8,
) -> (u32, u32, f32, bool) {
    let (img_w, img_h) = img.dimensions();
    let (tmpl_w, tmpl_h) = tmpl.dimensions();

    let mut best_x = 0;
    let mut best_y = 0;
    let mut best_similarity = 0.0f32;

    for y in 0..=img_h - tmpl_h {
        for x in 0..=img_w - tmpl_w {
            let mut total_diff = 0u32;
            let pixel_count = (tmpl_w * tmpl_h) as u32;
            
            for ty in 0..tmpl_h {
                for tx in 0..tmpl_w {
                    let p1 = img.get_pixel(x + tx, y + ty);
                    let p2 = tmpl.get_pixel(tx, ty);
                    
                    let diff_r = (p1[0] as i32 - p2[0] as i32).unsigned_abs() as u8;
                    let diff_g = (p1[1] as i32 - p2[1] as i32).unsigned_abs() as u8;
                    let diff_b = (p1[2] as i32 - p2[2] as i32).unsigned_abs() as u8;
                    
                    let max_diff = diff_r.max(diff_g).max(diff_b);
                    
                    if max_diff > tolerance {
                        total_diff += 1;
                    }
                }
            }
            
            let similarity = 1.0 - (total_diff as f32 / pixel_count as f32);
            
            if similarity > best_similarity {
                best_similarity = similarity;
                best_x = x;
                best_y = y;
            }
        }
    }

    (best_x, best_y, best_similarity, true)
}

fn draw_rectangle(
    img: &mut ImageBuffer<Rgba<u8>, Vec<u8>>,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
    color: Rgba<u8>,
) {
    let (img_w, img_h) = img.dimensions();

    for i in 0..width {
        let px = x + i;
        if px < img_w {
            if y < img_h {
                img.put_pixel(px, y, color);
            }
            let bottom_y = y + height;
            if bottom_y < img_h {
                img.put_pixel(px, bottom_y, color);
            }
        }
    }

    for i in 0..height {
        let py = y + i;
        if py < img_h {
            if x < img_w {
                img.put_pixel(x, py, color);
            }
            let right_x = x + width;
            if right_x < img_w {
                img.put_pixel(right_x, py, color);
            }
        }
    }
}

fn cmd_concat(
    images: &[PathBuf],
    output: &PathBuf,
    auto_overlap: bool,
    method: OverlapMethod,
    overlap_threshold: f64,
    min_overlap: u32,
) -> Result<()> {
    if images.is_empty() {
        anyhow::bail!("未提供图片路径");
    }

    if let Some(parent) = output.parent() {
        if !parent.as_os_str().is_empty() {
            match fs::create_dir_all(parent) {
                Ok(_) => {}
                Err(e) => println!("  警告: 无法创建输出目录: {}", e),
            }
        }
    }

    println!("正在拼接图片...");
    println!("  图片数量: {}", images.len());
    println!("  输出路径: {}", output.display());
    println!("  自动处理重叠: {}", auto_overlap);
    if auto_overlap {
        println!("  重叠检测方法: {:?}", method);
        println!("  重叠检测阈值: {}", overlap_threshold);
        println!("  最小重叠高度: {}", min_overlap);
    }

    let mut loaded_images: Vec<DynamicImage> = Vec::new();

    for (i, path) in images.iter().enumerate() {
        match image::open(path) {
            Ok(img) => {
                let (w, h) = img.dimensions();
                println!("  [{}] {} - {}x{}", i + 1, path.display(), w, h);
                loaded_images.push(img);
            }
            Err(e) => {
                println!("  [{}] {} - 加载失败: {}", i + 1, path.display(), e);
            }
        }
    }

    if loaded_images.is_empty() {
        anyhow::bail!("没有成功加载任何图片");
    }

    let result_image = if auto_overlap {
        concat_with_overlap_detection(&loaded_images, method, overlap_threshold, min_overlap)?
    } else {
        concat_simple(&loaded_images)?
    };

    let output_str = output.to_string_lossy().to_string();
    let output_path = if output_str.contains('/') && !output_str.contains('\\') {
        PathBuf::from(output_str.replace('/', "\\"))
    } else {
        output.clone()
    };

    if let Some(parent) = output_path.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = fs::create_dir_all(parent);
        }
    }

    result_image.save(&output_path).context("无法保存拼接结果")?;
    let (w, h) = result_image.dimensions();
    println!("\n拼接完成!");
    println!("  输出尺寸: {}x{}", w, h);
    println!("  输出: {}", output_path.display());

    Ok(())
}

fn normalize_images(images: &[DynamicImage]) -> Vec<DynamicImage> {
    if images.is_empty() {
        return Vec::new();
    }

    let min_width = images.iter().map(|img| img.width()).min().unwrap_or(0);

    images.iter().map(|img| {
        let (w, h) = img.dimensions();
        if w == min_width {
            img.clone()
        } else {
            img.crop_imm(0, 0, min_width, h)
        }
    }).collect()
}

fn concat_simple(images: &[DynamicImage]) -> Result<DynamicImage> {
    let normalized = normalize_images(images);
    
    let width = normalized.first().map(|img| img.width()).unwrap_or(0);
    let total_height: u32 = normalized.iter().map(|img| img.height()).sum();

    let mut result = ImageBuffer::new(width, total_height);
    let mut current_y = 0u32;

    for img in &normalized {
        let (img_width, height) = img.dimensions();
        let rgba_img = img.to_rgba8();

        for y in 0..height {
            for x in 0..img_width {
                let pixel = rgba_img.get_pixel(x, y);
                result.put_pixel(x, current_y + y, *pixel);
            }
        }

        current_y += height;
    }

    Ok(DynamicImage::ImageRgba8(result))
}

fn detect_overlap_exact(img1: &DynamicImage, img2: &DynamicImage, min_overlap: u32) -> u32 {
    let (width1, height1) = img1.dimensions();
    let (width2, height2) = img2.dimensions();

    let width = width1.min(width2);
    let max_possible_overlap = height1.min(height2);

    for overlap_height in (min_overlap..=max_possible_overlap).rev() {
        let is_overlap = (0..overlap_height).into_par_iter().all(|y| {
            (0..width).into_par_iter().all(|x| {
                let pixel1 = img1.get_pixel(x, height1 - overlap_height + y);
                let pixel2 = img2.get_pixel(x, y);
                pixel1 == pixel2
            })
        });

        if is_overlap {
            return overlap_height;
        }
    }

    0
}

fn detect_overlap_ssim(img1: &DynamicImage, img2: &DynamicImage, threshold: f64, min_overlap: u32) -> u32 {
    let (width1, height1) = img1.dimensions();
    let (width2, height2) = img2.dimensions();

    let width = width1.min(width2);
    let gray1 = img1.to_luma8();
    let gray2 = img2.to_luma8();

    let max_possible_overlap = height1.min(height2);

    let k1 = 0.01f64;
    let k2 = 0.03f64;
    let l = 255.0f64;
    let c1 = (k1 * l).powi(2);
    let c2 = (k2 * l).powi(2);

    for overlap_height in (min_overlap..=max_possible_overlap).rev() {
        let mut mean1 = 0.0;
        let mut mean2 = 0.0;
        let count = (width * overlap_height) as f64;

        for y in 0..overlap_height {
            for x in 0..width {
                let p1 = gray1.get_pixel(x, height1 - overlap_height + y)[0] as f64;
                let p2 = gray2.get_pixel(x, y)[0] as f64;
                mean1 += p1;
                mean2 += p2;
            }
        }
        mean1 /= count;
        mean2 /= count;

        let mut var1 = 0.0;
        let mut var2 = 0.0;
        let mut covar = 0.0;

        for y in 0..overlap_height {
            for x in 0..width {
                let p1 = gray1.get_pixel(x, height1 - overlap_height + y)[0] as f64;
                let p2 = gray2.get_pixel(x, y)[0] as f64;
                let d1 = p1 - mean1;
                let d2 = p2 - mean2;
                var1 += d1 * d1;
                var2 += d2 * d2;
                covar += d1 * d2;
            }
        }
        var1 /= count;
        var2 /= count;
        covar /= count;

        let numerator = (2.0 * mean1 * mean2 + c1) * (2.0 * covar + c2);
        let denominator = (mean1 * mean1 + mean2 * mean2 + c1) * (var1 + var2 + c2);
        let ssim = if denominator > 0.0 { numerator / denominator } else { 1.0 };

        if ssim >= threshold {
            return overlap_height;
        }
    }

    0
}

fn detect_overlap_histogram(img1: &DynamicImage, img2: &DynamicImage, threshold: f64, min_overlap: u32) -> u32 {
    let (width1, height1) = img1.dimensions();
    let (width2, height2) = img2.dimensions();

    let width = width1.min(width2);
    let max_possible_overlap = height1.min(height2);

    for overlap_height in (min_overlap..=max_possible_overlap).rev() {
        let mut hist1 = [0u32; 256];
        let mut hist2 = [0u32; 256];

        for y in 0..overlap_height {
            for x in 0..width {
                let pixel1 = img1.get_pixel(x, height1 - overlap_height + y);
                let pixel2 = img2.get_pixel(x, y);

                let gray1 = ((pixel1[0] as u32 + pixel1[1] as u32 + pixel1[2] as u32) / 3) as u8;
                let gray2 = ((pixel2[0] as u32 + pixel2[1] as u32 + pixel2[2] as u32) / 3) as u8;

                hist1[gray1 as usize] += 1;
                hist2[gray2 as usize] += 1;
            }
        }

        let total_pixels = (width * overlap_height) as f64;
        let mut similarity = 0.0;

        for i in 0..256 {
            let p1 = hist1[i] as f64 / total_pixels;
            let p2 = hist2[i] as f64 / total_pixels;
            similarity += p1.min(p2);
        }

        if similarity >= threshold {
            return overlap_height;
        }
    }

    0
}

fn concat_with_overlap_detection(
    images: &[DynamicImage],
    method: OverlapMethod,
    threshold: f64,
    min_overlap: u32,
) -> Result<DynamicImage> {
    if images.is_empty() {
        return Ok(DynamicImage::new_rgba8(0, 0));
    }

    let normalized = normalize_images(images);
    
    let min_width = normalized.first().map(|img| img.width()).unwrap_or(0);
    println!("  统一图片宽度: {}px", min_width);

    let mut incremental_parts = vec![normalized[0].clone()];

    for i in 1..normalized.len() {
        let prev_img = &normalized[i - 1];
        let curr_img = &normalized[i];

        let overlap_height = match method {
            OverlapMethod::Exact => detect_overlap_exact(prev_img, curr_img, min_overlap),
            OverlapMethod::Ssim => detect_overlap_ssim(prev_img, curr_img, threshold, min_overlap),
            OverlapMethod::Histogram => detect_overlap_histogram(prev_img, curr_img, threshold, min_overlap),
            OverlapMethod::RowWise => detect_overlap_rowwise(prev_img, curr_img, threshold, min_overlap),
        };

        let (_, height) = curr_img.dimensions();

        if overlap_height > 0 {
            println!("  [图片{}->{}] 检测到重叠: {}px", i, i + 1, overlap_height);
        }

        if overlap_height < height {
            let incremental_part = curr_img.crop_imm(0, overlap_height, curr_img.width(), height - overlap_height);
            incremental_parts.push(incremental_part);
        }
    }

    concat_simple(&incremental_parts)
}

fn detect_overlap_rowwise(img1: &DynamicImage, img2: &DynamicImage, threshold: f64, min_overlap: u32) -> u32 {
    let (width1, height1) = img1.dimensions();
    let (width2, height2) = img2.dimensions();

    let width = width1.min(width2);
    let max_possible_overlap = height1.min(height2);

    if max_possible_overlap < min_overlap {
        return 0;
    }

    let img1_rgba = img1.to_rgba8();
    let img2_rgba = img2.to_rgba8();

    let mut max_overlap = 0;
    let mut current_streak = 0;

    for offset in 1..=max_possible_overlap {
        let img1_row = height1 - offset;
        let img2_row = offset - 1;

        let mut diff_pixels = 0;
        for x in 0..width {
            let p1 = img1_rgba.get_pixel(x, img1_row);
            let p2 = img2_rgba.get_pixel(x, img2_row);

            let diff_r = (p1[0] as i32 - p2[0] as i32).unsigned_abs();
            let diff_g = (p1[1] as i32 - p2[1] as i32).unsigned_abs();
            let diff_b = (p1[2] as i32 - p2[2] as i32).unsigned_abs();

            let max_diff = diff_r.max(diff_g).max(diff_b);
            if max_diff > 30 {
                diff_pixels += 1;
            }
        }

        let similarity = 1.0 - (diff_pixels as f64 / width as f64);

        if similarity >= threshold {
            current_streak += 1;
            if current_streak >= min_overlap && current_streak > max_overlap {
                max_overlap = current_streak;
            }
        } else {
            if current_streak >= min_overlap && current_streak > max_overlap {
                max_overlap = current_streak;
            }
            current_streak = 0;
        }
    }

    if current_streak >= min_overlap && current_streak > max_overlap {
        max_overlap = current_streak;
    }

    max_overlap
}
