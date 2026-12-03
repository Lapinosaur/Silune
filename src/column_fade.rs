//! A stationary compositor layer above the page HWND during a reduced-motion fold.
use super::*;

impl Graphics {
    pub(crate) unsafe fn fade_column(
        &self,
        hwnd: HWND,
        area: D3D11_BOX,
        from: f32,
        to: f32,
    ) -> Result<()> {
        let width = area.right - area.left;
        let height = area.bottom - area.top;
        let surface = self.composition.CreateSurface(
            width,
            height,
            DXGI_FORMAT_B8G8R8A8_UNORM,
            DXGI_ALPHA_MODE_PREMULTIPLIED,
        )?;
        let source: ID3D11Texture2D = self.chain.GetBuffer(0)?;
        let context = source.GetDevice()?.GetImmediateContext()?;
        let mut offset = POINT::default();
        let destination: IDXGISurface = surface.BeginDraw(None, &mut offset)?;
        let copied = destination.cast::<ID3D11Texture2D>().map(|texture| {
            context.CopySubresourceRegion(
                &texture,
                0,
                offset.x as u32,
                offset.y as u32,
                0,
                &source,
                0,
                Some(&area),
            );
        });
        surface.EndDraw()?;
        copied?;
        let visual = self.composition.CreateVisual()?;
        visual.SetContent(&surface)?;
        visual.SetOffsetX2(area.left as f32)?;
        let opacity = self.composition.CreateAnimation()?;
        // Smoothstep at 200 ms, with zero velocity at either end.
        opacity.AddCubic(0., from, 0., 75. * (to - from), -250. * (to - from))?;
        opacity.End(0.2, to)?;
        let group = self.composition.CreateEffectGroup()?;
        group.SetOpacity(&opacity)?;
        visual.SetEffect(&group)?;
        let mut slot = self.column_target.borrow_mut();
        if slot.is_none() {
            *slot = Some(self.composition.CreateTargetForHwnd(hwnd, true)?);
        }
        if let Some(target) = slot.as_ref() {
            target.SetRoot(&visual)?;
        }
        self.composition.Commit()?;
        // Finish attaching before the caller exposes the new page area.
        self.composition.WaitForCommitCompletion()
    }

    pub(crate) unsafe fn end_column_fade(&self) {
        if let Some(target) = self.column_target.borrow_mut().take() {
            let _ = target.SetRoot(None);
            let _ = self.composition.Commit();
        }
    }
}
