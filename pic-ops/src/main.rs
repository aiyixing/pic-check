use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use image::{DynamicImage, GenericImageView, ImageBuffer, Rgba};
use template_matching::{find_extremes, match_template, MatchTemplateMethod};
use rayon::prelude::*;
use std::path::PathBuf;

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
    },
    #[clap(about = "通过小图片在大图片中定位")]
    Find {
        #[clap(help = "大图片路径")]
        image: PathBuf,
        #[clap(help = "小图片(模板)路径")]
        template: PathBuf,
        #[clap(short, long, help = "输出结果图片路径")]
        output: Option<PathBuf>,
        #[clap(short, long, default_value_t = 0.9, help = "匹配阈值 (0.0-1.0)")]
        threshold: f32,
    },
    #[clap(about = "垂直拼接多张图片")]
    Concat {
        #[clap(help = "图片路径列表(用逗号分隔)", value_delimiter = ',')]
        images: Vec<PathBuf>,
        #[clap(short, long, help = "输出图片路径")]
        output: PathBuf,
        #[clap(short, long, help = "检测并处理重叠部分")]
        auto_overlap: bool,
    },
    #[clap(about = "滚动截图功能")]
    Scroll {
        #[clap(short, long, default_value_t = 5, help = "滚动次数")]
        count: u32,
        #[clap(short, long, default_value_t = 1000, help = "滚动间隔(毫秒)")]
        delay: u64,
        #[clap(short, long, help = "输出图片路径")]
        output: PathBuf,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Commands::Diff {
            image1,
            image2,
            output,
            threshold,
        } => cmd_diff(&image1, &image2, output.as_ref(), threshold)?,
        Commands::Find {
            image,
            template,
            output,
            threshold,
        } => cmd_find(&image, &template, output.as_ref(), threshold)?,
        Commands::Concat {
            images,
            output,
            auto_overlap,
        } => cmd_concat(&images, &output, auto_overlap)?,
        Commands::Scroll {
            count,
            delay,
            output,
        } => cmd_scroll(count, delay, &output)?,
    }

    Ok(())
}

fn cmd_diff(
    image1: &PathBuf,
    image2: &PathBuf,
    output: Option<&PathBuf>,
    threshold: u8,
) -> Result<()> {
    println!("正在比对图片...");
    println!("  图片1: {}", image1.display());
    println!("  图片2: {}", image2.display());

    let img1 = image::open(image1).context("无法打开第一张图片")?;
    let img2 = image::open(image2).context("无法打开第二张图片")?;

    let (w1, h1) = img1.dimensions();
    let (w2, h2) = img2.dimensions();

    let width = w1.max(w2);
    let height = h1.max(h2);

    println!("  图片1尺寸: {}x{}", w1, h1);
    println!("  图片2尺寸: {}x{}", w2, h2);
    println!("  差异阈值: {}", threshold);

    let mut diff_count: u32 = 0;
    let total_pixels = (width * height) as u64;

    let mut diff_img = ImageBuffer::new(width, height);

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

            if max_diff > threshold {
                diff_img.put_pixel(x, y, Rgba([255, 0, 0, 255]));
                diff_count += 1;
            } else {
                let avg = ((pixel1[0] as u16 + pixel2[0] as u16) / 2) as u8;
                diff_img.put_pixel(x, y, Rgba([avg, avg, avg, 255]));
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
) -> Result<()> {
    println!("正在查找模板...");
    println!("  大图片: {}", image.display());
    println!("  模板图片: {}", template.display());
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

    let img_gray = img.to_luma32f();
    let tmpl_gray = tmpl.to_luma32f();

    println!("\n执行模板匹配...");

    let result = match_template(&img_gray, &tmpl_gray, MatchTemplateMethod::SumOfSquaredDifferences);
    let extremes = find_extremes(&result);

    let (best_x, best_y) = extremes.max_value_location;
    let max_score = extremes.max_value;

    let score = max_score;
    println!("\n匹配结果:");
    println!("  最佳匹配位置: ({}, {})", best_x, best_y);
    println!("  匹配得分: {:.4}", score);

    if score >= threshold {
        println!("  状态: 匹配成功!");
    } else {
        println!("  状态: 未达到阈值要求");
    }

    if let Some(output_path) = output {
        let mut result_img = img.to_rgba8();

        for i in 0..tmpl_w {
            let y1 = best_y.saturating_sub(2);
            let y2 = (best_y + tmpl_h + 2).min(img_h);
            if best_x + i < img_w {
                for y in y1..y2 {
                    result_img.put_pixel(best_x + i, y, Rgba([255, 0, 0, 255]));
                }
            }
        }
        for i in 0..tmpl_h {
            let x1 = best_x.saturating_sub(2);
            let x2 = (best_x + tmpl_w + 2).min(img_w);
            if best_y + i < img_h {
                for x in x1..x2 {
                    result_img.put_pixel(x, best_y + i, Rgba([255, 0, 0, 255]));
                }
            }
        }

        let result_image = DynamicImage::ImageRgba8(result_img);
        result_image.save(output_path).context("无法保存结果图片")?;
        println!("  结果图片已保存: {}", output_path.display());
    }

    Ok(())
}

fn cmd_concat(images: &[PathBuf], output: &PathBuf, auto_overlap: bool) -> Result<()> {
    if images.is_empty() {
        anyhow::bail!("未提供图片路径");
    }

    println!("正在拼接图片...");
    println!("  图片数量: {}", images.len());
    println!("  输出路径: {}", output.display());
    println!("  自动处理重叠: {}", auto_overlap);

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
        concat_with_overlap_detection(&loaded_images)?
    } else {
        concat_simple(&loaded_images)?
    };

    result_image.save(output).context("无法保存拼接结果")?;
    println!("\n拼接完成! 输出: {}", output.display());

    Ok(())
}

fn concat_simple(images: &[DynamicImage]) -> Result<DynamicImage> {
    let max_width = images.iter().map(|img| img.width()).max().unwrap_or(0);
    let total_height: u32 = images.iter().map(|img| img.height()).sum();

    let mut result = ImageBuffer::new(max_width, total_height);
    let mut current_y = 0u32;

    for img in images {
        let (width, height) = img.dimensions();

        for y in 0..height {
            for x in 0..width {
                let pixel = img.get_pixel(x, y);
                result.put_pixel(x, current_y + y, pixel);
            }
        }

        current_y += height;
    }

    Ok(DynamicImage::ImageRgba8(result))
}

fn detect_overlap(img1: &DynamicImage, img2: &DynamicImage) -> u32 {
    let (width, height1) = img1.dimensions();
    let (_, height2) = img2.dimensions();

    let max_possible_overlap = height1.min(height2);

    for overlap_height in (1..=max_possible_overlap).rev() {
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

fn concat_with_overlap_detection(images: &[DynamicImage]) -> Result<DynamicImage> {
    if images.is_empty() {
        return Ok(DynamicImage::new_rgba8(0, 0));
    }

    let mut incremental_parts = vec![images[0].clone()];

    for i in 1..images.len() {
        let prev_img = &images[i - 1];
        let curr_img = &images[i];

        let overlap_height = detect_overlap(prev_img, curr_img);

        let (_, height) = curr_img.dimensions();

        if overlap_height < height {
            let incremental_part = curr_img.crop_imm(0, overlap_height, curr_img.width(), height - overlap_height);
            incremental_parts.push(incremental_part);
            println!("  检测到重叠: {}px", overlap_height);
        }
    }

    concat_simple(&incremental_parts)
}

fn cmd_scroll(count: u32, delay: u64, output: &PathBuf) -> Result<()> {
    println!("滚动截图功能需要图形环境支持");
    println!("  滚动次数: {}", count);
    println!("  滚动间隔: {}ms", delay);
    println!("  输出路径: {}", output.display());
    println!("\n提示: 在无图形环境下，建议使用其他截图工具配合本工具的图片拼接功能");
    Ok(())
}