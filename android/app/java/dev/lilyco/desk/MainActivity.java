package dev.lilyco.desk;

import android.app.Activity;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.system.Os;
import android.view.View;
import android.view.WindowInsets;
import android.webkit.ValueCallback;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceRequest;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.FrameLayout;
import android.widget.Toast;

import java.io.File;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.util.zip.ZipEntry;
import java.util.zip.ZipInputStream;

/**
 * 小白入口：点桌面图标 -> 进程内起同一套 Lilyco Desk 本机服务 -> WebView 打开它。
 * 用户不需要知道 IP / 端口。
 *
 * 与桌面端共享 desk_server::serve_ready 与同一份前端 dist，唯一区别是这里不唤起
 * 原生窗口，而是内嵌系统 WebView。
 */
public class MainActivity extends Activity {
    private static String BASE;
    private static final int REQ_FILE = 1001;

    /** android/src/lib.rs 导出的 Java_dev_lilyco_desk_MainActivity_nativeStart */
    private static native int nativeStart();

    private WebView web;
    private ValueCallback<Uri[]> filePathCallback;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        try {
            prepare();
        } catch (Throwable t) {
            Toast.makeText(this, "初始化失败: " + t.getMessage(), Toast.LENGTH_LONG).show();
            return;
        }

        web = new WebView(this);
        WebSettings s = web.getSettings();
        s.setJavaScriptEnabled(true);
        s.setDomStorageEnabled(true);
        s.setAllowFileAccess(false);
        s.setMediaPlaybackRequiresUserGesture(false);
        // 本机 127.0.0.1 的页面与 /api/* 留在 WebView 内；外链甩给系统浏览器
        web.setWebViewClient(new WebViewClient() {
            @Override
            public boolean shouldOverrideUrlLoading(WebView v, WebResourceRequest req) {
                Uri uri = req.getUrl();
                String url = uri.toString();
                if (url.startsWith(BASE + "/") || url.equals(BASE)) {
                    return false;
                }
                if (!"http".equals(uri.getScheme()) && !"https".equals(uri.getScheme())) {
                    return true;
                }
                if (!req.isForMainFrame()) {
                    return true;
                }
                try {
                    startActivity(new Intent(Intent.ACTION_VIEW, uri));
                } catch (Exception ignored) {
                    // 没有能处理该链接的 App：留在原地，别崩
                }
                return true;
            }
        });
        // 前端的上传/导入用 <input type=file>，没有 WebChromeClient 点了没反应
        web.setWebChromeClient(new WebChromeClient() {
            @Override
            public boolean onShowFileChooser(WebView v, ValueCallback<Uri[]> cb,
                                             WebChromeClient.FileChooserParams params) {
                if (filePathCallback != null) {
                    filePathCallback.onReceiveValue(null);
                }
                filePathCallback = cb;
                try {
                    startActivityForResult(
                            Intent.createChooser(params.createIntent(), "选择文件"), REQ_FILE);
                } catch (Exception e) {
                    filePathCallback = null;
                    Toast.makeText(MainActivity.this, "无法打开文件选择器", Toast.LENGTH_SHORT).show();
                    return false;
                }
                return true;
            }
        });
        FrameLayout root = new FrameLayout(this);
        root.setBackgroundColor(0xff191919);
        root.setOnApplyWindowInsetsListener(new View.OnApplyWindowInsetsListener() {
            @Override
            public WindowInsets onApplyWindowInsets(View v, WindowInsets insets) {
                v.setPadding(insets.getSystemWindowInsetLeft(), insets.getSystemWindowInsetTop(),
                        insets.getSystemWindowInsetRight(), insets.getSystemWindowInsetBottom());
                return insets.consumeSystemWindowInsets();
            }
        });
        root.addView(web);
        setContentView(root);
        waitAndLoad();
    }

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        if (requestCode != REQ_FILE || filePathCallback == null) {
            return;
        }
        Uri[] results = WebChromeClient.FileChooserParams.parseResult(resultCode, data);
        filePathCallback.onReceiveValue(results);
        filePathCallback = null;
    }

    @Override
    public void onBackPressed() {
        if (web != null && web.canGoBack()) {
            web.goBack();
        } else {
            super.onBackPressed();
        }
    }

    /**
     * Rust 侧 std::env::temp_dir() 读 TMPDIR，DeskConfig::load_runtime 读 DESK_CONFIG，
     * default_dist() 读 DESK_DIST，home.rs 读 DESK_HOME。都必须先于 loadLibrary 设好，
     * 否则 JNI 里 OnceLock 已经把服务线程拉起来了。
     */
    private void prepare() throws Exception {
        File files = getFilesDir();
        File cache = getCacheDir();
        File dist = new File(files, "dist");
        unpackDist(dist);

        // 下载/缓存落到外部私有目录，用户能在「文件」里看到，而不是藏在 cache
        File downloads = getExternalFilesDir(android.os.Environment.DIRECTORY_DOWNLOADS);
        File temp = downloads != null ? downloads : cache;
        if (!temp.isDirectory()) temp.mkdirs();
        File deskHome = new File(files, ".config/lilyco-desk");
        if (!deskHome.isDirectory() && !deskHome.mkdirs()) {
            throw new IllegalStateException("无法创建数据目录 " + deskHome);
        }

        Os.setenv("HOME", files.getAbsolutePath(), true);
        Os.setenv("TMPDIR", temp.getAbsolutePath(), true);
        Os.setenv("DESK_HOME", deskHome.getAbsolutePath(), true);
        Os.setenv("DESK_DIST", dist.getAbsolutePath(), true);

        System.loadLibrary("desk_android");
        int port = nativeStart();
        if (port <= 0) throw new IllegalStateException("无法启动本机服务");
        BASE = "http://127.0.0.1:" + port;
    }

    /** assets/dist.zip 每次冷启动重解，免去升级后的缓存一致性问题。 */
    private void unpackDist(File dist) throws Exception {
        deleteRecursive(dist);
        if (!dist.mkdirs() && !dist.isDirectory()) {
            throw new IllegalStateException("无法创建 dist 目录");
        }
        byte[] buf = new byte[16384];
        try (InputStream in = getAssets().open("dist.zip");
             ZipInputStream zis = new ZipInputStream(in)) {
            ZipEntry e;
            while ((e = zis.getNextEntry()) != null) {
                String name = e.getName();
                if (name.startsWith("/") || name.contains("..")) {
                    zis.closeEntry();
                    continue;
                }
                File out = new File(dist, name);
                if (e.isDirectory()) {
                    out.mkdirs();
                } else {
                    File parent = out.getParentFile();
                    if (parent != null && !parent.isDirectory() && !parent.mkdirs()) {
                        throw new IllegalStateException("无法创建目录 " + parent);
                    }
                    try (OutputStream os = new FileOutputStream(out)) {
                        int n;
                        while ((n = zis.read(buf)) > 0) os.write(buf, 0, n);
                    }
                }
                zis.closeEntry();
            }
        }
        if (!new File(dist, "index.html").isFile()) {
            throw new IllegalStateException("assets/dist.zip 缺少 index.html");
        }
    }

    private static void deleteRecursive(File f) {
        if (!f.exists()) return;
        File[] kids = f.listFiles();
        if (kids != null) for (File k : kids) deleteRecursive(k);
        f.delete();
    }

    private void waitAndLoad() {
        // 用匿名内部类而非 lambda：纯 javac -bootclasspath android.jar 无 LambdaMetafactory，
        // 避免 invokedynamic 编译失败，也省掉 d8 的 lambda desugar。
        new Thread(new Runnable() {
            @Override
            public void run() {
                boolean up = false;
                for (int i = 0; i < 80; i++) {
                    if (ping()) {
                        up = true;
                        break;
                    }
                    try {
                        Thread.sleep(250);
                    } catch (InterruptedException ignored) {
                        break;
                    }
                }
                final boolean ok = up;
                web.post(new Runnable() {
                    @Override
                    public void run() {
                        if (ok) {
                            web.loadUrl(BASE + "/");
                        } else {
                            Toast.makeText(MainActivity.this,
                                    "本地服务启动失败，请重启应用", Toast.LENGTH_LONG).show();
                        }
                    }
                });
            }
        }, "lilyco-desk-wait").start();
    }

    private static boolean ping() {
        HttpURLConnection c = null;
        try {
            c = (HttpURLConnection) new URL(BASE + "/api/boot").openConnection();
            c.setConnectTimeout(400);
            c.setReadTimeout(400);
            c.setRequestMethod("GET");
            return c.getResponseCode() == 200;
        } catch (Exception e) {
            return false;
        } finally {
            if (c != null) c.disconnect();
        }
    }
}
