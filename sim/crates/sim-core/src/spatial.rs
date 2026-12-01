//! Chunk-aligned uniform spatial grid shared by perception, gathering, trade,
//! wildlife, and viewer viewport culling.

pub const CELL_SIZE: f32 = 128.0;

#[derive(Clone, Debug, Default)]
pub struct SpatialGrid {
    cols: usize,
    rows: usize,
    agent_cells: Vec<Vec<u32>>,
    patch_cells: Vec<Vec<u32>>,
    market_cells: Vec<Vec<u32>>,
    animal_cells: Vec<Vec<u32>>,
}

impl SpatialGrid {
    pub fn new(width: f32, height: f32) -> Self {
        let cols = (width / CELL_SIZE).ceil().max(1.0) as usize;
        let rows = (height / CELL_SIZE).ceil().max(1.0) as usize;
        let total = cols * rows;
        Self {
            cols,
            rows,
            agent_cells: vec![Vec::new(); total],
            patch_cells: vec![Vec::new(); total],
            market_cells: vec![Vec::new(); total],
            animal_cells: vec![Vec::new(); total],
        }
    }

    #[inline]
    fn cell_coords(&self, x: f32, y: f32) -> (usize, usize) {
        let cx = ((x / CELL_SIZE).floor() as isize).clamp(0, self.cols as isize - 1) as usize;
        let cy = ((y / CELL_SIZE).floor() as isize).clamp(0, self.rows as isize - 1) as usize;
        (cx, cy)
    }

    #[inline]
    fn cell_index(&self, cx: usize, cy: usize) -> usize {
        cy * self.cols + cx
    }

    pub fn clear_agents(&mut self) {
        for cell in &mut self.agent_cells {
            cell.clear();
        }
    }

    pub fn insert_agent(&mut self, id: u32, x: f32, y: f32) {
        let (cx, cy) = self.cell_coords(x, y);
        let idx = self.cell_index(cx, cy);
        self.agent_cells[idx].push(id);
    }

    pub fn clear_patches(&mut self) {
        for cell in &mut self.patch_cells {
            cell.clear();
        }
    }

    pub fn insert_patch(&mut self, id: u32, x: f32, y: f32) {
        let (cx, cy) = self.cell_coords(x, y);
        let idx = self.cell_index(cx, cy);
        self.patch_cells[idx].push(id);
    }

    pub fn clear_markets(&mut self) {
        for cell in &mut self.market_cells {
            cell.clear();
        }
    }

    pub fn insert_market(&mut self, id: u32, x: f32, y: f32) {
        let (cx, cy) = self.cell_coords(x, y);
        let idx = self.cell_index(cx, cy);
        self.market_cells[idx].push(id);
    }

    pub fn clear_animals(&mut self) {
        for cell in &mut self.animal_cells {
            cell.clear();
        }
    }

    pub fn insert_animal(&mut self, id: u32, x: f32, y: f32) {
        let (cx, cy) = self.cell_coords(x, y);
        let idx = self.cell_index(cx, cy);
        self.animal_cells[idx].push(id);
    }

    fn query_rect_bucket(
        &self,
        buckets: &[Vec<u32>],
        min_x: f32,
        min_y: f32,
        max_x: f32,
        max_y: f32,
        limit: usize,
        out: &mut Vec<u32>,
    ) {
        out.clear();
        if self.cols == 0 || self.rows == 0 || limit == 0 {
            return;
        }
        let (c0, r0) = self.cell_coords(min_x, min_y);
        let (c1, r1) = self.cell_coords(max_x, max_y);
        for r in r0..=r1 {
            for c in c0..=c1 {
                for &id in &buckets[self.cell_index(c, r)] {
                    out.push(id);
                    if out.len() >= limit {
                        return;
                    }
                }
            }
        }
    }

    pub fn agents_in_rect(
        &self,
        min_x: f32,
        min_y: f32,
        max_x: f32,
        max_y: f32,
        limit: usize,
    ) -> Vec<u32> {
        let mut out = Vec::new();
        self.query_rect_bucket(
            &self.agent_cells,
            min_x,
            min_y,
            max_x,
            max_y,
            limit,
            &mut out,
        );
        out
    }

    pub fn animals_in_rect(
        &self,
        min_x: f32,
        min_y: f32,
        max_x: f32,
        max_y: f32,
        limit: usize,
    ) -> Vec<u32> {
        let mut out = Vec::new();
        self.query_rect_bucket(
            &self.animal_cells,
            min_x,
            min_y,
            max_x,
            max_y,
            limit,
            &mut out,
        );
        out
    }

    pub fn patches_near(&self, x: f32, y: f32, radius: f32, limit: usize) -> Vec<u32> {
        let mut out = Vec::new();
        self.query_rect_bucket(
            &self.patch_cells,
            x - radius,
            y - radius,
            x + radius,
            y + radius,
            limit,
            &mut out,
        );
        out
    }

    pub fn markets_near(&self, x: f32, y: f32, radius: f32, limit: usize) -> Vec<u32> {
        let mut out = Vec::new();
        self.query_rect_bucket(
            &self.market_cells,
            x - radius,
            y - radius,
            x + radius,
            y + radius,
            limit,
            &mut out,
        );
        out
    }

    pub fn agents_near(&self, x: f32, y: f32, radius: f32, limit: usize) -> Vec<u32> {
        let mut out = Vec::new();
        self.query_rect_bucket(
            &self.agent_cells,
            x - radius,
            y - radius,
            x + radius,
            y + radius,
            limit,
            &mut out,
        );
        out
    }

    pub fn animals_near(&self, x: f32, y: f32, radius: f32, limit: usize) -> Vec<u32> {
        let mut out = Vec::new();
        self.query_rect_bucket(
            &self.animal_cells,
            x - radius,
            y - radius,
            x + radius,
            y + radius,
            limit,
            &mut out,
        );
        out
    }
}
