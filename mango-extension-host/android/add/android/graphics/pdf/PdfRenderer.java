package android.graphics.pdf;

import android.graphics.Bitmap;
import android.graphics.Matrix;
import android.graphics.Rect;
import android.os.ParcelFileDescriptor;
import java.awt.Color;
import java.awt.Graphics2D;
import java.awt.RenderingHints;
import java.io.IOException;
import org.apache.pdfbox.Loader;
import org.apache.pdfbox.pdmodel.PDDocument;
import org.apache.pdfbox.pdmodel.PDPage;
import org.apache.pdfbox.pdmodel.common.PDRectangle;
import org.apache.pdfbox.pdmodel.encryption.InvalidPasswordException;
import org.apache.pdfbox.rendering.PDFRenderer;

public final class PdfRenderer implements AutoCloseable {
    static {
        // Where it keeps the list of this machine's fonts; the home folder is not its to write in
        if (System.getProperty("pdfbox.fontcache") == null) System.setProperty("pdfbox.fontcache", System.getProperty("java.io.tmpdir"));
    }

    private final PDDocument document;
    private final PDFRenderer renderer;

    public PdfRenderer(ParcelFileDescriptor file) throws IOException {
        try {
            document = Loader.loadPDF(file.file());
        } catch (InvalidPasswordException e) {
            throw new SecurityException("The PDF asks for a password", e);
        }
        renderer = new PDFRenderer(document);
        renderer.setSubsamplingAllowed(true);
    }

    public int getPageCount() {
        return document.getNumberOfPages();
    }

    public boolean shouldScaleForPrinting() {
        return true;
    }

    public Page openPage(int index) {
        return new Page(index);
    }

    @Override
    public void close() {
        try {
            document.close();
        } catch (IOException e) {
            throw new IllegalStateException(e);
        }
    }

    public final class Page implements AutoCloseable {
        public static final int RENDER_MODE_FOR_DISPLAY = 1;
        public static final int RENDER_MODE_FOR_PRINT = 2;

        private final int index;
        private final float width;
        private final float height;

        private Page(int index) {
            PDPage page = document.getPage(index);
            PDRectangle box = page.getCropBox();
            boolean onItsSide = page.getRotation() % 180 != 0;
            this.index = index;
            width = onItsSide ? box.getHeight() : box.getWidth();
            height = onItsSide ? box.getWidth() : box.getHeight();
        }

        public int getIndex() {
            return index;
        }

        public int getWidth() {
            return (int) width;
        }

        public int getHeight() {
            return (int) height;
        }

        /** On white. Without a matrix the page fills the bitmap, or the part of it named. */
        public void render(Bitmap to, Rect part, Matrix matrix, int mode) {
            Graphics2D graphics = to.getImage().createGraphics();
            try {
                graphics.setBackground(Color.WHITE);
                graphics.setRenderingHint(RenderingHints.KEY_ANTIALIASING, RenderingHints.VALUE_ANTIALIAS_ON);
                graphics.setRenderingHint(RenderingHints.KEY_INTERPOLATION, RenderingHints.VALUE_INTERPOLATION_BICUBIC);
                Rect area = part == null ? new Rect(0, 0, to.getWidth(), to.getHeight()) : part;
                int across = area.right - area.left, down = area.bottom - area.top;
                graphics.clipRect(area.left, area.top, across, down);
                if (matrix == null) graphics.translate(area.left, area.top);
                else graphics.transform(matrix.transform());
                renderer.renderPageToGraphics(index, graphics, matrix == null ? across / width : 1, matrix == null ? down / height : 1);
            } catch (IOException e) {
                throw new IllegalStateException(e);
            } finally {
                graphics.dispose();
            }
        }

        @Override
        public void close() {}
    }
}
