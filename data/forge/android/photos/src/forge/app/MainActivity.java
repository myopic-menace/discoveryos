package forge.app;

import android.app.Activity;
import android.content.Intent;
import android.graphics.Bitmap;
import android.graphics.ImageDecoder;
import android.net.Uri;
import android.os.Bundle;
import android.provider.MediaStore;
import android.view.View;
import android.widget.GridLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.Toast;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.util.Arrays;
import java.util.Comparator;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

// <part>
/** Photos from the camera or the phone, kept small in the app's own folder. Needs no permission. */
public class MainActivity extends Activity {
    private static final int CAMERA = 1, PICK = 2;
    private final ExecutorService work = Executors.newSingleThreadExecutor();

    @Override protected void onCreate(Bundle saved) { super.onCreate(saved); show(); }

    private File folder() { File f = new File(getFilesDir(), "photos"); f.mkdirs(); return f; }

    private void takePhoto() {
        Uri to = Files.uri(this, new File(Files.folder(this), "new.jpg")); // the camera writes here
        open(new Intent(MediaStore.ACTION_IMAGE_CAPTURE).putExtra(MediaStore.EXTRA_OUTPUT, to).addFlags(Intent.FLAG_GRANT_WRITE_URI_PERMISSION | Intent.FLAG_GRANT_READ_URI_PERMISSION), CAMERA);
    }

    private void open(Intent i, int code) {
        try { startActivityForResult(i, code); } catch (android.content.ActivityNotFoundException e) { Toast.makeText(this, "No app here can do that", Toast.LENGTH_LONG).show(); }
    }

    @Override protected void onActivityResult(int code, int result, Intent data) {
        if (result != RESULT_OK) return;
        Uri from = code == CAMERA ? Files.uri(this, new File(Files.folder(this), "new.jpg")) : data == null ? null : data.getData();
        if (from != null) work.execute(() -> keep(from));
    }

    /** At most 1600 dots on the long side, turned the right way up. */
    private void keep(Uri from) {
        try {
            Bitmap b = ImageDecoder.decodeBitmap(ImageDecoder.createSource(getContentResolver(), from), (d, info, s) -> {
                int w = info.getSize().getWidth(), h = info.getSize().getHeight();
                float k = Math.min(1f, 1600f / Math.max(w, h));
                d.setTargetSize(Math.max(1, Math.round(w * k)), Math.max(1, Math.round(h * k)));
                d.setAllocator(ImageDecoder.ALLOCATOR_SOFTWARE);
            });
            File part = new File(getCacheDir(), "part.jpg"); // whole first, then in its place
            try (FileOutputStream o = new FileOutputStream(part)) { b.compress(Bitmap.CompressFormat.JPEG, 85, o); }
            if (!part.renameTo(new File(folder(), System.currentTimeMillis() + ".jpg"))) throw new IOException("no room");
            runOnUiThread(() -> { if (!isDestroyed()) show(); });
        } catch (IOException e) { runOnUiThread(() -> Toast.makeText(this, "That picture couldn't be read", Toast.LENGTH_LONG).show()); }
    }

    private void show() {
        LinearLayout page = Ui.page(this);
        Parts.title(page, "Photos");
        Ui.add(page, Parts.main(Ui.button(this, "Take a photo", this::takePhoto)), 16);
        Ui.add(page, Ui.button(this, "Choose one", () -> open(new Intent(Intent.ACTION_GET_CONTENT).setType("image/*").addCategory(Intent.CATEGORY_OPENABLE), PICK)), 8);
        File[] all = folder().listFiles();
        if (all == null || all.length == 0) { Ui.add(page, Parts.soft(this, "No photos yet."), 32); return; }
        Arrays.sort(all, Comparator.comparing(File::getName).reversed()); // the newest first
        GridLayout grid = new GridLayout(this);
        grid.setColumnCount(3);
        int side = (getResources().getDisplayMetrics().widthPixels - Ui.dp(this, 40)) / 3;
        for (File f : all) {
            ImageView v = new ImageView(this);
            v.setScaleType(ImageView.ScaleType.CENTER_CROP);
            v.setPadding(3, 3, 3, 3);
            v.setContentDescription("Photo");
            v.setOnClickListener(x -> Parts.ask(this, "Delete this photo?", "Delete", () -> { f.delete(); show(); }));
            grid.addView(v, side, side);
            work.execute(() -> small(f, side, v));
        }
        Ui.add(page, grid, 16);
    }

    private void small(File f, int side, ImageView v) {
        try {
            Bitmap b = ImageDecoder.decodeBitmap(ImageDecoder.createSource(f), (d, info, s) -> d.setTargetSampleSize(Math.max(1, Math.min(info.getSize().getWidth(), info.getSize().getHeight()) / side)));
            runOnUiThread(() -> v.setImageBitmap(b));
        } catch (IOException e) { runOnUiThread(() -> v.setVisibility(View.GONE)); }
    }

    @Override protected void onDestroy() { work.shutdown(); super.onDestroy(); }
}
// </part>
