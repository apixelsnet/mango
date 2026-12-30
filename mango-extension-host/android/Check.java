import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.ColorMatrix;
import android.graphics.ColorMatrixColorFilter;
import android.graphics.Matrix;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.Rect;
import android.graphics.RectF;
import android.graphics.Typeface;
import android.graphics.pdf.PdfRenderer;
import android.icu.text.BreakIterator;
import android.icu.text.Collator;
import android.icu.text.Normalizer2;
import android.icu.text.RuleBasedCollator;
import android.icu.text.StringSearch;
import android.os.LocaleList;
import android.os.ParcelFileDescriptor;
import android.text.Layout;
import android.text.SpannableString;
import android.text.Spanned;
import android.text.StaticLayout;
import android.text.TextPaint;
import android.text.style.MetricAffectingSpan;
import app.cash.quickjs.QuickJs;
import app.cash.quickjs.QuickJsException;
import java.io.File;
import java.nio.ByteBuffer;
import java.text.StringCharacterIterator;
import java.util.Arrays;
import java.util.Locale;
import mango.android.PageScript;
import org.apache.pdfbox.pdmodel.PDDocument;
import org.apache.pdfbox.pdmodel.PDPage;
import org.apache.pdfbox.pdmodel.PDPageContentStream;
import org.apache.pdfbox.pdmodel.common.PDRectangle;

/** Draws with the finished classes and looks at the pixels, and tries what is not a picture; the build runs it. */
public class Check implements Runnable {
    private static final int A = 0xffff0000, B = 0xff00ff00, C = 0xff0000ff, D = 0xffffffff;
    private static int failed;

    public static void main(String[] args) throws Exception {
        pictures();
        shapes();
        text();
        pdf();
        sorting();
        scripts();
        if (failed > 0) System.exit(1);
        System.out.println("the finished classes do as they should");
    }

    /** What a web view's script hands back, out of what the browser answers, and a source's own script on a thread like the host's. */
    private static void scripts() throws Exception {
        String[][] answers = {
            {"{\"result\":{\"type\":\"string\",\"value\":\"a \\\"b\\\"\"}}", "\"a \\\"b\\\"\""},
            {"{\"result\":{\"type\":\"object\",\"value\":{\"z\":1,\"a\":[true,null]}}}", "{\"z\":1,\"a\":[true,null]}"},
            {"{\"result\":{\"type\":\"number\",\"value\":5}}", "5"},
            {"{\"result\":{\"type\":\"undefined\"}}", "null"},
            {"{\"result\":{\"type\":\"object\",\"subtype\":\"null\",\"value\":null}}", "null"},
            {"{\"result\":{\"type\":\"object\"},\"exceptionDetails\":{\"text\":\"Uncaught\"}}", "null"},
            {null, "null"},
        };
        for (String[] answer : answers) check("a script's value in " + answer[0], PageScript.value(answer[0]).equals(answer[1]), PageScript.value(answer[0]));
        Thread small = new Thread(null, new Check(), "small", 512 << 10);
        small.start();
        small.join();
    }

    @Override
    public void run() {
        try (QuickJs engine = QuickJs.create()) {
            engine.evaluate("var seen = 40");
            Object sum = engine.evaluate("seen" + "+1".repeat(4000));
            check("a deeply nested script", sum.equals(4040), sum);
            Object pair = engine.evaluate("['a', 'b']");
            check("a script's list", pair instanceof String[] texts && String.join("", texts).equals("ab"), pair);
            try {
                check("a script that fails", false, engine.evaluate("missing()"));
            } catch (QuickJsException e) {
                check("a script that fails", String.valueOf(e.getMessage()).contains("missing"), e);
            }
        } catch (Throwable e) {
            check("scripts on a small stack", false, e);
        }
    }

    private static void check(String what, boolean good, Object got) {
        if (good) return;
        failed++;
        System.err.println("WRONG: " + what + ": " + got);
    }

    private static Bitmap blank(int width, int height) {
        return Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888);
    }

    private static void pixels(String what, Bitmap bitmap, int... expected) {
        int[] got = new int[bitmap.getWidth() * bitmap.getHeight()];
        bitmap.getPixels(got, 0, bitmap.getWidth(), 0, 0, bitmap.getWidth(), bitmap.getHeight());
        check(what, Arrays.equals(got, expected), Arrays.stream(got).mapToObj(Integer::toHexString).toList());
    }

    private static void pictures() {
        Bitmap four = Bitmap.createBitmap(new int[] {A, B, C, D}, 2, 2, Bitmap.Config.ARGB_8888);
        pixels("a bitmap from colors", four, A, B, C, D);

        Bitmap copied = blank(2, 1);
        copied.copyPixelsFromBuffer(ByteBuffer.wrap(new byte[] {1, 2, 3, -1, -1, 0, 0, -1}));
        pixels("pixels from a buffer, red first", copied, 0xff010203, 0xffff0000);

        Bitmap turned = blank(2, 2);
        Canvas canvas = new Canvas(turned);
        int before = canvas.save();
        canvas.rotate(90, 1, 1);
        canvas.drawBitmap(four, null, new Rect(0, 0, 2, 2), null);
        canvas.restoreToCount(before);
        pixels("a quarter turn", turned, C, A, D, B);
        canvas.drawBitmap(four, null, new RectF(0, 0, 2, 2), null);
        pixels("back where it was after restore", turned, A, B, C, D);

        Bitmap mirrored = blank(2, 2);
        canvas = new Canvas(mirrored);
        canvas.translate(1, 1);
        canvas.rotate(-180);
        canvas.scale(-1, 1);
        canvas.drawBitmap(four, new Rect(0, 0, 2, 2), new RectF(-1, -1, 1, 1), null);
        pixels("half a turn and a mirror", mirrored, C, D, A, B);

        Bitmap large = blank(4, 2);
        new Canvas(large).drawBitmap(four, new Rect(0, 0, 2, 1), new RectF(0, 0, 4, 2), null);
        pixels("a part made larger", large, A, A, B, B, A, A, B, B);

        // A new paint smooths what is made larger or smaller, and must leave the pixels of a moved or turned tile alone
        Bitmap tiles = blank(2, 2);
        canvas = new Canvas(tiles);
        canvas.drawBitmap(four, new Rect(0, 0, 1, 2), new Rect(1, 0, 2, 2), new Paint());
        canvas.drawBitmap(four, new Rect(1, 0, 2, 2), new RectF(0, 0, 1, 2), new Paint());
        pixels("two tiles changing places", tiles, B, A, D, C);
        canvas.rotate(90, 1, 1);
        canvas.drawBitmap(four, new Rect(0, 0, 2, 2), new Rect(0, 0, 2, 2), new Paint());
        pixels("a quarter turn with a paint", tiles, C, A, D, B);

        Bitmap beyond = blank(2, 2);
        new Canvas(beyond).drawBitmap(four, new Rect(1, 1, 3, 3), new Rect(0, 0, 2, 2), null);
        pixels("a part that goes past the edge", beyond, D, 0, 0, 0);

        Bitmap clipped = blank(2, 2);
        canvas = new Canvas(clipped);
        canvas.save();
        canvas.clipRect(1f, 0f, 2f, 1f);
        canvas.drawBitmap(four, null, new Rect(0, 0, 2, 2), null);
        pixels("only inside the clip", clipped, 0, B, 0, 0);
        canvas.restore();
        canvas.drawBitmap(four, null, new Rect(0, 0, 2, 2), null);
        pixels("no clip after restore", clipped, A, B, C, D);

        Matrix matrix = new Matrix();
        matrix.postScale(2, 1);
        matrix.postTranslate(1, 0);
        Paint inverted = new Paint();
        inverted.setFilterBitmap(false);
        inverted.setColorFilter(new ColorMatrixColorFilter(new ColorMatrix(new float[] {-1, 0, 0, 0, 255, 0, -1, 0, 0, 255, 0, 0, -1, 0, 255, 0, 0, 0, 1, 0})));
        Bitmap placed = blank(5, 2);
        new Canvas(placed).drawBitmap(four, matrix, inverted);
        pixels("by a matrix, colors inverted", placed, 0, 0xff00ffff, 0xff00ffff, 0xffff00ff, 0xffff00ff, 0, 0xffffff00, 0xffffff00, 0xff000000, 0xff000000);
    }

    private static void shapes() {
        Rect rect = new Rect(0, 0, 10, 6);
        rect.inset(1, 2);
        check("Rect", rect.equals(new Rect(1, 2, 9, 4)) && rect.width() == 8 && rect.height() == 2 && !rect.isEmpty() && rect.exactCenterX() == 5, rect);

        Bitmap page = blank(20, 20);
        Canvas canvas = new Canvas(page);
        Paint paint = new Paint();
        paint.setColor(A);
        canvas.drawCircle(10, 10, 5, paint);
        check("a filled circle", page.getPixel(10, 10) == A && page.getPixel(4, 4) == 0, Integer.toHexString(page.getPixel(4, 4)));
        paint.setStyle(Paint.Style.STROKE);
        paint.setStrokeWidth(2);
        paint.setColor(C);
        canvas.drawRoundRect(new RectF(2, 2, 18, 18), 4, 4, paint);
        check("an outline with round corners", page.getPixel(10, 2) == C && page.getPixel(10, 10) == A && page.getPixel(1, 1) == 0, Integer.toHexString(page.getPixel(10, 2)));
        Path path = new Path();
        path.moveTo(0, 0);
        path.lineTo(6, 0);
        path.lineTo(0, 6);
        path.close();
        paint.setStyle(Paint.Style.FILL);
        canvas.drawPath(path, paint);
        check("a path", page.getPixel(1, 1) == C && page.getPixel(5, 5) != C, Integer.toHexString(page.getPixel(1, 1)));
    }

    /** The left and right edge of what is dark. */
    private static int[] ink(Bitmap page) {
        int left = page.getWidth(), right = -1;
        for (int x = 0; x < page.getWidth(); x++) {
            for (int y = 0; y < page.getHeight(); y++) {
                if (Color.red(page.getPixel(x, y)) < 128) {
                    left = Math.min(left, x);
                    right = x;
                }
            }
        }
        return new int[] {left, right};
    }

    private static int[] drawn(String text, Paint paint) {
        Bitmap page = blank(400, 60);
        page.eraseColor(Color.WHITE);
        new Canvas(page).drawText(text, 200, 40, paint);
        return ink(page);
    }

    private static void text() {
        Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
        paint.setColor(Color.BLACK);
        paint.setTextSize(30);
        float width = paint.measureText("Hamburg");
        check("a measured text", width > 80 && width < 180, width);
        Paint.FontMetrics metrics = paint.getFontMetrics();
        check("up is below zero", metrics.ascent < -15 && metrics.descent > 3 && metrics.top <= metrics.ascent && paint.ascent() == metrics.ascent, metrics);

        int[] left = drawn("Hamburg", paint);
        check("drawn from the left", Math.abs(left[0] - 200) < 5 && Math.abs(left[1] - 200 - width) < 5, Arrays.toString(left));
        paint.setTextAlign(Paint.Align.CENTER);
        int[] centered = drawn("Hamburg", paint);
        check("drawn around the middle", Math.abs(centered[0] + centered[1] - 400) < 8, Arrays.toString(centered));
        paint.setTextAlign(Paint.Align.LEFT);

        paint.setTextScaleX(1.5f);
        check("stretched", Math.abs(paint.measureText("Hamburg") - width * 1.5f) < 3, paint.measureText("Hamburg"));
        check("a copy is stretched too", new Paint(paint).getTextScaleX() == 1.5f && new Paint(paint).measureText("Hamburg") == paint.measureText("Hamburg"), new Paint(paint).getTextScaleX());
        paint.setTextScaleX(1);
        paint.setLetterSpacing(0.2f);
        check("spaced", Math.abs(paint.measureText("Hamburg") - width - 7 * 6) < 8, paint.measureText("Hamburg") - width);
        paint.setLetterSpacing(0);
        check("as before", Math.abs(paint.measureText("Hamburg") - width) < 1, paint.measureText("Hamburg"));

        paint.setStyle(Paint.Style.STROKE);
        paint.setStrokeWidth(4);
        paint.setStrokeJoin(Paint.Join.ROUND);
        int[] outline = drawn("Hamburg", paint);
        check("the outline is around the letters", outline[0] < left[0] && outline[1] > left[1] && outline[0] > left[0] - 5, Arrays.toString(outline));

        Typeface bold = Typeface.create(Typeface.SANS_SERIF, Typeface.BOLD_ITALIC);
        check("a bold italic font", bold.isBold() && bold.isItalic() && !Typeface.create(bold, Typeface.NORMAL).isBold(), bold.getStyle());
        Paint heavy = new Paint();
        heavy.setTextSize(30);
        heavy.setTypeface(bold);
        check("a paint keeps the style and its size", heavy.getTypeface().isItalic() && heavy.getTypeface().isBold() && heavy.getTextSize() == 30, heavy.getTypeface().getFont());
        check("glyphs", heavy.hasGlyph("a") && !heavy.hasGlyph("\uDBFF\uDFFD"), "hasGlyph");

        TextPaint body = new TextPaint();
        body.setColor(Color.BLACK);
        body.setTextSize(30);
        SpannableString marked = new SpannableString("one two");
        marked.setSpan(new Large(), 4, 7, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
        StaticLayout layout = StaticLayout.Builder.obtain(marked, 0, marked.length(), body, 380).setAlignment(Layout.Alignment.ALIGN_NORMAL).build();
        Bitmap page = blank(400, 120);
        page.eraseColor(Color.WHITE);
        layout.draw(new Canvas(page));
        check("a marked part has its own paint", ink(page)[1] > body.measureText("one two") + 20, Arrays.toString(ink(page)));
    }

    /** One page, 200 by 100, with a red square in its lower left corner; turned a quarter, the square is in the upper left. */
    private static void pdf() throws Exception {
        File file = File.createTempFile("check", ".pdf");
        for (int turn = 0; turn <= 90; turn += 90) {
            try (PDDocument document = new PDDocument()) {
                PDPage page = new PDPage(new PDRectangle(200, 100));
                page.setRotation(turn);
                document.addPage(page);
                try (PDPageContentStream content = new PDPageContentStream(document, page)) {
                    content.setNonStrokingColor(1f, 0f, 0f);
                    content.addRect(0, 0, 50, 50);
                    content.fill();
                }
                document.save(file);
            }
            try (ParcelFileDescriptor open = ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY); PdfRenderer pdf = new PdfRenderer(open)) {
                PdfRenderer.Page page = pdf.openPage(0);
                Bitmap drawn = blank(page.getWidth() * 2, page.getHeight() * 2);
                drawn.eraseColor(Color.WHITE);
                page.render(drawn, null, null, PdfRenderer.Page.RENDER_MODE_FOR_DISPLAY);
                boolean size = pdf.getPageCount() == 1 && page.getWidth() == (turn == 0 ? 200 : 100);
                int inside = drawn.getPixel(20, turn == 0 ? 180 : 20), outside = drawn.getPixel(turn == 0 ? 120 : 180, turn == 0 ? 180 : 20);
                check("a page of a PDF, turned by " + turn, size && inside == A && outside == D, Integer.toHexString(inside) + " " + Integer.toHexString(outside));
            }
        }
        file.delete();
    }

    private static void sorting() {
        LocaleList locales = LocaleList.getDefault();
        check("the languages", locales.size() == 1 && locales.get(0).equals(Locale.getDefault()) && LocaleList.forLanguageTags("pt-BR,en").get(1).equals(Locale.ENGLISH), locales);
        RuleBasedCollator names = (RuleBasedCollator) Collator.getInstance(Locale.of("es"));
        names.setStrength(Collator.PRIMARY);
        names.setNumericCollation(true);
        check("sorted as people do", names.freeze().compare("Capítulo 2", "capitulo 10") < 0 && names.compare("Á", "a") == 0, "Collator");
        RuleBasedCollator letters = (RuleBasedCollator) Collator.getInstance();
        letters.setStrength(Collator.PRIMARY);
        StringSearch search = new StringSearch("dos", new StringCharacterIterator("uno DOS tres dos"), letters);
        check("found whatever its case", search.first() == 4 && search.next() == 13 && search.next() == StringSearch.DONE, search.getIndex());
        BreakIterator words = BreakIterator.getWordInstance();
        words.setText("uno dos");
        check("words", words.first() == 0 && words.next() == 3 && words.getRuleStatus() == BreakIterator.WORD_LETTER, words.current());
        check("one form of a text", Normalizer2.getNFKCCasefoldInstance().normalize("ＡÉ").equals("aé"), "Normalizer2");
    }

    private static class Large extends MetricAffectingSpan {
        @Override
        public void updateMeasureState(TextPaint paint) {
            paint.setTextSize(60);
        }

        @Override
        public void updateDrawState(TextPaint paint) {
            paint.setTextSize(60);
        }
    }
}
