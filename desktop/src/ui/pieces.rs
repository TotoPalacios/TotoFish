use egui::{ColorImage, Context, TextureHandle, TextureOptions};
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{Options, Resolvers, Tree};
use shakmaty::{Color, Role};

const PIECE_PX: u32 = 128;

const SVG_WP: &[u8] = include_bytes!("../../assets/pieces/wP.svg");
const SVG_WN: &[u8] = include_bytes!("../../assets/pieces/wN.svg");
const SVG_WB: &[u8] = include_bytes!("../../assets/pieces/wB.svg");
const SVG_WR: &[u8] = include_bytes!("../../assets/pieces/wR.svg");
const SVG_WQ: &[u8] = include_bytes!("../../assets/pieces/wQ.svg");
const SVG_WK: &[u8] = include_bytes!("../../assets/pieces/wK.svg");
const SVG_BP: &[u8] = include_bytes!("../../assets/pieces/bP.svg");
const SVG_BN: &[u8] = include_bytes!("../../assets/pieces/bN.svg");
const SVG_BB: &[u8] = include_bytes!("../../assets/pieces/bB.svg");
const SVG_BR: &[u8] = include_bytes!("../../assets/pieces/bR.svg");
const SVG_BQ: &[u8] = include_bytes!("../../assets/pieces/bQ.svg");
const SVG_BK: &[u8] = include_bytes!("../../assets/pieces/bK.svg");

pub struct PieceTextures {
    textures: [TextureHandle; 12],
}

fn piece_index(color: Color, role: Role) -> usize {
    let base = if color == Color::White { 0 } else { 6 };
    let off = match role {
        Role::Pawn => 0,
        Role::Knight => 1,
        Role::Bishop => 2,
        Role::Rook => 3,
        Role::Queen => 4,
        Role::King => 5,
    };
    base + off
}

fn rasterize_svg(bytes: &[u8], name: &str, ctx: &Context) -> TextureHandle {
    let opt = Options::default();
    let resolvers = Resolvers::default();
    let image = match Tree::from_data(bytes, &opt, &resolvers) {
        Ok(tree) => {
            let mut pixmap = Pixmap::new(PIECE_PX, PIECE_PX)
                .unwrap_or_else(|| Pixmap::new(1, 1).expect("pixmap"));
            let sz = tree.size();
            let sx = PIECE_PX as f32 / sz.width().max(1.0);
            let sy = PIECE_PX as f32 / sz.height().max(1.0);
            let scale = sx.min(sy);
            let dx = (PIECE_PX as f32 - sz.width() * scale) * 0.5;
            let dy = (PIECE_PX as f32 - sz.height() * scale) * 0.5;
            let transform = Transform::from_scale(scale, scale).post_translate(dx, dy);
            resvg::render(&tree, transform, &mut pixmap.as_mut());
            ColorImage::from_rgba_premultiplied(
                [PIECE_PX as usize, PIECE_PX as usize],
                pixmap.data(),
            )
        }
        Err(_) => ColorImage::filled([1, 1], egui::Color32::TRANSPARENT),
    };
    ctx.load_texture(name, image, TextureOptions::LINEAR)
}

impl PieceTextures {
    pub fn load(ctx: &Context) -> Self {
        let defs = [
            (SVG_WP, "piece_wP"),
            (SVG_WN, "piece_wN"),
            (SVG_WB, "piece_wB"),
            (SVG_WR, "piece_wR"),
            (SVG_WQ, "piece_wQ"),
            (SVG_WK, "piece_wK"),
            (SVG_BP, "piece_bP"),
            (SVG_BN, "piece_bN"),
            (SVG_BB, "piece_bB"),
            (SVG_BR, "piece_bR"),
            (SVG_BQ, "piece_bQ"),
            (SVG_BK, "piece_bK"),
        ];
        let textures = defs.map(|(svg, name)| rasterize_svg(svg, name, ctx));
        Self { textures }
    }

    pub fn get(&self, color: Color, role: Role) -> &TextureHandle {
        &self.textures[piece_index(color, role)]
    }
}
