import com.android.tools.r8.*;
import com.android.tools.r8.origin.Origin;
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.*;
import java.util.concurrent.*;
import java.util.regex.*;
import java.util.stream.*;
import java.util.zip.*;
import javax.tools.*;
import org.w3c.dom.*;

/**
 * Builds an Android app from a folder, without Gradle and without internet.
 *
 *   android build DIR [--try]        makes OUT/app.apk, not signed yet (Sign.java does that)
 *   android check DIR                only compiles
 *   android test DIR                 DIR/test/*.js with Node, DIR/test/*.java with Java
 *   android look DIR PIC.png [...]   opens it without a phone (LookMain.java)
 *   android try DIR STEPS.txt PICS   many tests at once, in one go (TryMain.java)
 *   android docs WORDS               what Android's classes really offer
 *
 * A project is AndroidManifest.xml, res/, src/, and maybe assets/ and test/.
 * Its version comes from app.properties, or else from a build.sh of the kind
 * Lumen has. Nothing of the project is run by build or check, and nothing is
 * written in DIR: --out OUT says where, DIR/build otherwise.
 */
public class Kit {
    static final Path ROOT = Path.of(System.getProperty("kit"));
    static final Path JAR = ROOT.resolve("platform/android.jar");
    static final String A = "http://schemas.android.com/apk/res/android";

    /** Something the person writing the app has to put right. */
    static class Wrong extends RuntimeException { Wrong(String m) { super(m); } }

    public static void main(String[] a) throws Exception {
        int code = 0;
        try {
            String what = a.length > 0 ? a[0] : "";
            List<String> rest = new ArrayList<>(Arrays.asList(a).subList(Math.min(1, a.length), a.length));
            boolean trial = rest.remove("--try");
            int o = rest.indexOf("--out");
            Path out = null;
            if (o >= 0) {
                if (o + 1 >= rest.size()) throw new Wrong("--out needs a folder after it.");
                out = Path.of(rest.remove(o + 1)).toAbsolutePath();
                rest.remove(o);
            } else if (rest.size() == 2 && List.of("build", "check", "test").contains(what)) out = Path.of(rest.remove(1)).toAbsolutePath();
            if (what.equals("docs")) Docs.find(String.join(" ", rest));
            else if (rest.isEmpty()) throw new Wrong("Say what to do and in which folder: android build DIR, check DIR, test DIR, look DIR OUT.png, try DIR STEPS.txt PICS, docs WORDS");
            else {
                Project p = new Project(folder(rest.get(0)), out, trial);
                switch (what) {
                    case "check" -> { p.resources(); p.compile(); System.out.println("It compiles."); }
                    case "build" -> { p.resources(); p.compile(); p.dex(); p.pack(); }
                    case "test" -> code = Tests.run(p) ? 0 : 1;
                    case "look" -> { p.waits = true; p.resources(); p.compile(); code = look(p, rest.subList(1, rest.size())); }
                    case "try" -> { p.waits = true; p.resources(); p.compile(); code = tries(p, rest.subList(1, rest.size())); }
                    default -> throw new Wrong("There is no \"" + what + "\" here.");
                }
            }
        } catch (Wrong e) {
            System.out.println(e.getMessage());
            code = 1;
        }
        System.out.flush();
        System.exit(code);
    }

    static class Project {
        boolean waits;                // only opened here, where a step can let time pass
        final Path dir, to, out;      // the project, where the app goes, and what is only needed on the way
        final boolean old;            // written for the old dx tool: Java 8, no lambdas
        final String script;          // its build.sh, if it has one
        final Document manifest;
        final String pack;            // the package its code and R are in
        final String id;              // what the phone knows the app by
        final Properties props = new Properties();
        final String version, code, min, target;

        Project(Path dir, Path to, boolean trial) throws Exception {
            this.dir = dir;
            Path m = dir.resolve("AndroidManifest.xml");
            if (!Files.isRegularFile(m)) throw new Wrong("AndroidManifest.xml: missing. A project needs AndroidManifest.xml, res/ and src/.");
            this.to = to == null ? dir.resolve("build") : to;
            out = this.to.resolve("work");
            clear(out);
            Files.createDirectories(out.resolve("gen"));
            if (Files.exists(dir.resolve("app.properties"))) try (Reader r = Files.newBufferedReader(dir.resolve("app.properties"))) { props.load(r); }
            script = Files.exists(dir.resolve("build.sh")) ? Files.readString(dir.resolve("build.sh")) : "";
            old = script.contains("dx.jar");
            manifest = xml(m);
            Element top = manifest.getDocumentElement();
            pack = top.getAttribute("package");
            if (!pack.matches("[a-zA-Z_]\\w*(\\.[a-zA-Z_]\\w*)+")) throw new Wrong("AndroidManifest.xml: <manifest> needs package=\"forge.app\" (at least two words with a dot).");
            Element sdk = first(top, "uses-sdk");
            version = pick(props.getProperty("version"), in(script, "VERSION:-([^}\"]+)"), top.getAttributeNS(A, "versionName"), "1.0");
            code = pick(props.getProperty("code"), in(script, "CODE:-([0-9]+)"), top.getAttributeNS(A, "versionCode"), "1");
            min = pick(props.getProperty("min"), in(script, "--min-sdk-version[ =]([0-9]+)"), sdk == null ? null : sdk.getAttributeNS(A, "minSdkVersion"), "31");
            target = pick(props.getProperty("target"), in(script, "--target-sdk-version[ =]([0-9]+)"), sdk == null ? null : sdk.getAttributeNS(A, "targetSdkVersion"), "36");
            String real = pick(props.getProperty("id"), null, null, pack);
            if (!real.matches("[a-z][a-z0-9_]*(\\.[a-z][a-z0-9_]*)+")) throw new Wrong("app.properties: id must look like my.app.name (small letters, digits and dots).");
            // A copy to try beside the real app: its own ID and name, so it
            // neither replaces the installed app nor sees what that app holds.
            id = trial ? real + ".try" : real;
            settle(trial);
        }

        /** The manifest as the phone gets it: whole class names, the app's own ID. */
        void settle(boolean trial) {
            Element top = manifest.getDocumentElement(), app = first(top, "application");
            if (app == null) throw new Wrong("AndroidManifest.xml: there is no <application>.");
            String name = props.getProperty("name");
            for (Element e : all(top)) {
                NamedNodeMap at = e.getAttributes();
                for (int i = 0; i < at.getLength(); i++) {
                    Attr x = (Attr) at.item(i);
                    String v = x.getValue().replace("${applicationId}", id), n = x.getLocalName();
                    boolean cls = A.equals(x.getNamespaceURI()) && (n.equals("targetActivity") || n.equals("parentActivityName") || n.equals("backupAgent")
                        || n.equals("name") && List.of("application", "activity", "activity-alias", "service", "receiver", "provider").contains(e.getTagName()));
                    if (cls && v.startsWith(".")) v = pack + v;
                    else if (cls && !v.contains(".")) v = pack + "." + v;
                    if (n != null && n.equals("authorities")) v = Arrays.stream(v.split(";")).map(this::mine).collect(Collectors.joining(";"));
                    x.setValue(v);
                }
            }
            if (name != null) app.setAttributeNS(A, "android:label", name.startsWith("@") ? "\\" + name : name);
            if (trial) {
                String label = words(app.getAttributeNS(A, "label")) + " (try)";
                for (Element e : all(top)) if (e == app || e.hasAttributeNS(A, "label") && e.getElementsByTagName("category").getLength() > 0 && launches(e)) e.setAttributeNS(A, "android:label", label);
            }
            top.setAttribute("package", id);
        }

        boolean launches(Element e) {
            for (Element c : all(e)) if (c.getTagName().equals("category") && c.getAttributeNS(A, "name").equals("android.intent.category.LAUNCHER")) return true;
            return false;
        }

        String mine(String authority) { return !id.equals(pack) && (authority.equals(pack) || authority.startsWith(pack + ".")) ? id + authority.substring(pack.length()) : authority; }

        /** The words behind "@string/app_name". */
        String words(String label) {
            if (!label.startsWith("@string/")) return label;
            try (Stream<Path> f = Files.list(dir.resolve("res/values"))) {
                for (Path p : f.filter(x -> x.toString().endsWith(".xml")).toList())
                    for (Element e : all(xml(p).getDocumentElement()))
                        if (e.getTagName().equals("string") && e.getAttribute("name").equals(label.substring(8))) return e.getTextContent().replace("\\'", "'");
            } catch (Exception e) { /* then without a name */ }
            return "App";
        }

        void resources() throws Exception {
            Path m = out.resolve("AndroidManifest.xml");
            var t = javax.xml.transform.TransformerFactory.newInstance().newTransformer();
            t.transform(new javax.xml.transform.dom.DOMSource(manifest), new javax.xml.transform.stream.StreamResult(m.toFile()));
            List<String> link = new ArrayList<>(List.of(aapt(), "link", "-I", JAR.toString(), "--manifest", m.toString(),
                "--min-sdk-version", min, "--target-sdk-version", target, "--version-code", code, "--version-name", version,
                "--custom-package", pack, "--java", out.resolve("gen").toString(), "--auto-add-overlay", "-o", out.resolve("base.apk").toString()));
            if (Files.isDirectory(dir.resolve("res"))) {
                Path res = dir.resolve("res"), flat = out.resolve("res.zip");
                if (!id.equals(pack)) res = renamed(res);
                aapt(res, List.of(aapt(), "compile", "--dir", res.toString(), "-o", flat.toString()));
                link.add(flat.toString());
            }
            if (Files.isDirectory(dir.resolve("assets"))) link.addAll(2, List.of("-A", dir.resolve("assets").toString()));
            aapt(null, link);
        }

        /** res/xml may name the app too (shortcuts, for one). */
        Path renamed(Path res) throws IOException {
            Path to = out.resolve("res");
            for (Path f : files(res, "")) {
                Path at = to.resolve(res.relativize(f));
                Files.createDirectories(at.getParent());
                if (f.getParent().getFileName().toString().startsWith("xml") && f.toString().endsWith(".xml")) Files.writeString(at, Files.readString(f).replace("\"" + pack + "\"", "\"" + id + "\""));
                else Files.copy(f, at);
            }
            return to;
        }

        String aapt() { return ROOT.resolve("aapt2/aapt2").toString(); }

        void aapt(Path res, List<String> cmd) throws Exception {
            var r = run(cmd, dir, Map.of(), 300);
            if (r.code == 0) return;
            String said = r.said.replace(out.resolve("AndroidManifest.xml").toString(), "AndroidManifest.xml").replace(out + "/", "").replace(dir + "/", "");
            throw new Wrong(said.lines().filter(l -> !l.isBlank() && !l.equals("error: failed linking file resources.")).limit(40).collect(Collectors.joining("\n")));
        }

        void compile() throws Exception {
            Path classes = Files.createDirectories(out.resolve("classes"));
            List<Path> src = files(dir.resolve("src"), ".java");
            if (src.isEmpty()) throw new Wrong("src/: there is no Java code.");
            Path gen = out.resolve("gen");
            String all = src.stream().map(Kit::read).collect(Collectors.joining("\n"));
            Path bc = gen.resolve(pack.replace('.', '/') + "/BuildConfig.java");
            if (all.contains("BuildConfig") && src.stream().noneMatch(f -> f.endsWith("BuildConfig.java"))) {
                Files.createDirectories(bc.getParent());
                String own = in(script, "(?s)BuildConfig\\.java <<'?(?:\\w+)'?\\n(.*?)\\n(?:JAVA|EOF|J|X|END)\\n");
                Files.writeString(bc, own != null ? own.replace("$VERSION", version).replace("${VERSION}", version).replace("$CODE", code).replace("${CODE}", code)
                    : "package " + pack + ";\npublic final class BuildConfig { public static final String VERSION = \"" + version + "\"; public static final int CODE = " + code + "; }\n");
            }
            if (!id.equals(pack)) src = own(src);
            if (waits) src = waiting(src);
            src = new ArrayList<>(src);
            src.addAll(files(gen, ".java"));
            List<String> with = old ? List.of("-source", "8", "-target", "8", "-bootclasspath", JAR.toString())
                : List.of("-source", "17", "-target", "17", "--system", ROOT.resolve("system").toString(), "-classpath", JAR.toString());
            javac(src, with, classes, out.resolve("src"));
        }

        /** The code of an app with another ID: where it names itself, it names the new one. */
        List<Path> own(List<Path> src) throws IOException {
            Set<String> names = new HashSet<>(List.of(pack));
            for (Element e : all(xml(dir.resolve("AndroidManifest.xml")).getDocumentElement()))
                if (e.hasAttributeNS(A, "authorities")) names.addAll(List.of(e.getAttributeNS(A, "authorities").split(";")));
            List<Path> to = new ArrayList<>();
            for (Path f : src) {
                String t = Files.readString(f), was = t;
                for (String n : names) if (!mine(n).equals(n)) t = t.replace("\"" + n + "\"", "\"" + mine(n) + "\"");
                if (t.equals(was)) { to.add(f); continue; }
                Path at = out.resolve("src").resolve(dir.resolve("src").relativize(f));
                Files.createDirectories(at.getParent());
                Files.writeString(at, t);
                to.add(at);
            }
            return to;
        }

        /** The clock an app asks, as the many ways to ask it: with the time added that the step "wait" let pass. */
        static final String LATER = "Long.getLong(\"look.later\", 0L)", NOW = "(System.currentTimeMillis() + " + LATER + ")";
        static final String[][] CLOCKS = {
            {"\\bnew\\s+(?:java\\.util\\.)?Date\\s*\\(\\s*\\)", "new java.util.Date(" + NOW + ")"},
            {"(?<![\\w.])(?:java\\.util\\.)?Calendar\\.getInstance\\(\\s*\\)", "new java.util.Calendar.Builder().setInstant(" + NOW + ").build()"},
            {"\\b(LocalDate|LocalDateTime|LocalTime|ZonedDateTime|OffsetDateTime|YearMonth|Year|Instant)\\.now\\(\\s*(?:(?:java\\.time\\.)?ZoneId\\.systemDefault\\(\\))?\\s*\\)", "$1.now(java.time.Clock.offset(java.time.Clock.systemDefaultZone(), java.time.Duration.ofMillis(" + LATER + ")))"},
        };

        List<Path> waiting(List<Path> src) throws IOException {
            List<Path> to = new ArrayList<>();
            Path mine = out.resolve("src");
            for (Path f : src) {
                String was = Files.readString(f), t = was.replaceAll("(?<!\\w)(?:java\\.lang\\.)?System\\.currentTimeMillis\\(\\s*\\)", java.util.regex.Matcher.quoteReplacement(NOW));
                for (String[] c : CLOCKS) t = t.replaceAll(c[0], c[1]);
                if (t.equals(was)) { to.add(f); continue; }
                Path at = f.startsWith(mine) ? f : mine.resolve(dir.resolve("src").relativize(f));
                Files.createDirectories(at.getParent());
                Files.writeString(at, t);
                to.add(at);
            }
            return to;
        }

        void javac(List<Path> src, List<String> with, Path classes, Path copies) throws Exception {
            JavaCompiler c = ToolProvider.getSystemJavaCompiler();
            var found = new DiagnosticCollector<JavaFileObject>();
            List<String> o = new ArrayList<>(List.of("-nowarn", "-proc:none", "-Xlint:none", "-Xmaxerrs", "40", "-encoding", "UTF-8", "-d", classes.toString()));
            o.addAll(with);
            StringWriter more = new StringWriter();
            try (var fm = c.getStandardFileManager(found, null, StandardCharsets.UTF_8)) {
                boolean ok = c.getTask(more, fm, found, o, null, fm.getJavaFileObjectsFromPaths(src)).call();
                if (ok) return;
            }
            StringBuilder b = new StringBuilder(more.toString());
            for (var d : found.getDiagnostics()) {
                if (d.getKind() != javax.tools.Diagnostic.Kind.ERROR) continue;
                String where = "";
                Path f = null;
                if (d.getSource() != null) {
                    f = Path.of(d.getSource().toUri());
                    f = f.startsWith(copies) ? Path.of("src").resolve(copies.relativize(f)) : dir.relativize(f);
                    where = f + ":" + d.getLineNumber() + ": ";
                }
                b.append(where).append(d.getMessage(Locale.ENGLISH).replaceAll("\\n\\s*", "\n  ")).append('\n');
                if (d.getSource() != null) {
                    // The line as the app has it, not as the copy with another clock does.
                    Path own = dir.resolve(f);
                    String[] l = (Files.exists(own) ? Files.readString(own) : d.getSource().getCharContent(true).toString()).split("\n", -1);
                    int n = (int) d.getLineNumber() - 1;
                    if (n >= 0 && n < l.length) b.append("  > ").append(l[n].strip()).append('\n');
                }
            }
            throw new Wrong(b.toString().strip());
        }

        void dex() throws Exception {
            Path dex = Files.createDirectories(out.resolve("dex"));
            if (old) {
                var r = run(List.of(java(), "-Xmx1g", "-jar", ROOT.resolve("dx.jar").toString(), "--dex", "--min-sdk-version=26", "--output=" + dex.resolve("classes.dex"), out.resolve("classes").toString()), dir, Map.of(), 300);
                if (!Files.exists(dex.resolve("classes.dex"))) throw new Wrong("This app is built with Android's older tool (dx), which takes no lambdas or other newer Java:\n" + r.said.lines().limit(20).collect(Collectors.joining("\n")));
                return;
            }
            var said = new ArrayList<String>();
            DiagnosticsHandler h = new DiagnosticsHandler() {
                @Override public void error(com.android.tools.r8.Diagnostic d) { said.add(d.getOrigin() + ": " + d.getDiagnosticMessage()); }
                @Override public void warning(com.android.tools.r8.Diagnostic d) { said.add(d.getDiagnosticMessage()); }
            };
            try {
                D8.run(D8Command.builder(h).addLibraryFiles(JAR).setMinApiLevel(Integer.parseInt(min)).setMode(CompilationMode.DEBUG)
                    .addProgramFiles(files(out.resolve("classes"), ".class")).setOutput(dex, OutputMode.DexIndexed).build());
            } catch (CompilationFailedException e) {
                throw new Wrong(said.stream().limit(20).collect(Collectors.joining("\n")) + (said.isEmpty() ? e.toString() : ""));
            }
        }

        /** Puts the code beside the resources, everything a phone reads in place on a 4 byte edge. */
        void pack() throws Exception {
            Path apk = to.resolve("app.apk"), half = out.resolve("app.apk");
            try (ZipFile in = new ZipFile(out.resolve("base.apk").toFile()); var n = new Counted(new BufferedOutputStream(Files.newOutputStream(half))); var z = new ZipOutputStream(n)) {
                for (ZipEntry e : Collections.list(in.entries())) add(z, n, e.getName(), in.getInputStream(e).readAllBytes(), e.getMethod() == ZipEntry.STORED);
                for (Path d : files(out.resolve("dex"), ".dex")) add(z, n, d.getFileName().toString(), Files.readAllBytes(d), false);
                Path lib = dir.resolve("lib");
                if (Files.isDirectory(lib)) for (Path f : files(lib, ".so")) add(z, n, "lib/" + lib.relativize(f), Files.readAllBytes(f), false);
            }
            Files.move(half, apk, StandardCopyOption.REPLACE_EXISTING);
            System.out.println(apk + "\nid=" + id + "\nname=" + words(first(manifest.getDocumentElement(), "application").getAttributeNS(A, "label")) + "\nversion=" + version + "\ncode=" + code + "\nbytes=" + Files.size(apk));
        }

        static void add(ZipOutputStream z, Counted n, String name, byte[] b, boolean stored) throws IOException {
            ZipEntry e = new ZipEntry(name);
            e.setTimeLocal(java.time.LocalDateTime.of(2020, 1, 1, 0, 0));
            if (stored) {
                CRC32 c = new CRC32();
                c.update(b);
                e.setMethod(ZipEntry.STORED);
                e.setSize(b.length);
                e.setCrc(c.getValue());
                z.flush();
                // Android's own padding field: its number, its length, the step, then zeros.
                long at = n.count + 30 + name.getBytes(StandardCharsets.UTF_8).length + 6;
                int pad = (int) ((4 - at % 4) % 4);
                byte[] x = new byte[6 + pad];
                x[0] = 0x35; x[1] = (byte) 0xd9; x[2] = (byte) (2 + pad); x[4] = 4;
                e.setExtra(x);
            }
            z.putNextEntry(e);
            z.write(b);
            z.closeEntry();
        }
    }

    static class Counted extends FilterOutputStream {
        long count;
        Counted(OutputStream o) { super(o); }
        @Override public void write(int b) throws IOException { out.write(b); count++; }
        @Override public void write(byte[] b, int s, int l) throws IOException { out.write(b, s, l); count += l; }
    }

    /** Opens the app in Robolectric, in a Java of its own. */
    static int look(Project p, List<String> args) throws Exception {
        if (args.isEmpty()) throw new Wrong("Say where the picture goes: android look DIR OUT.png");
        // Where the caller meant it: the app itself is opened from its own folder.
        List<String> a = new ArrayList<>(args);
        a.set(0, Path.of(a.get(0)).toAbsolutePath().toString());
        var r = run(opener(p, "LookMain", a), p.dir, Map.of(), 240);
        String said = r.said.lines().filter(l -> l.startsWith("LOOK ")).map(l -> l.substring(5)).collect(Collectors.joining("\n"));
        System.out.println(said.isEmpty() ? "It couldn't be opened here:\n" + r.said.lines().limit(30).collect(Collectors.joining("\n")) : said);
        return r.code == 0 && !said.isEmpty() ? 0 : 1;
    }

    /** Runs a list of tests on the app. What came of each is said as soon as it is known. */
    static int tries(Project p, List<String> args) throws Exception {
        if (args.size() < 2) throw new Wrong("Say which tests and where the pictures go: android try DIR STEPS.txt PICS");
        Path steps = Path.of(args.get(0)).toAbsolutePath(), pics = Path.of(args.get(1)).toAbsolutePath();
        if (!Files.isRegularFile(steps)) throw new Wrong("There is no file " + args.get(0));
        Files.createDirectories(pics);
        // What looks wrong is said once, however many screens have it.
        Set<String> wrong = new LinkedHashSet<>();
        int all = 1 + (int) Files.readAllLines(steps).stream().filter(l -> l.strip().startsWith("test:")).count();
        for (int next = 0; next < all; ) {
            List<String> a = new ArrayList<>(List.of(steps.toString(), pics.toString(), "" + next));
            a.addAll(args.subList(2, args.size()));
            var r = run(opener(p, "TryMain", a), p.dir, Map.of(), 150 + 35 * (all - next));
            String now = null;
            boolean spoke = false;
            for (String l : r.said.lines().filter(l -> l.startsWith("LOOK ")).map(l -> l.substring(5)).toList()) {
                spoke = true;
                if (l.startsWith("@ ")) { String[] w = l.split(" ", 3); next = Integer.parseInt(w[1]) + 1; now = w[2]; }
                else if (l.startsWith("! ")) wrong.add(l);
                else if (next == 1 && now != null && l.startsWith("PASS ")) now = null;
                else if (next == 1 && (now != null || r.code == 1)) System.out.println(l.replaceFirst("^FAIL the app opens: ", ""));
                else { System.out.println(l); if (l.startsWith("PASS ") || l.startsWith("FAIL ")) now = null; }
            }
            if (!spoke) { System.out.println("It couldn't be opened here:\n" + r.said.lines().limit(30).collect(Collectors.joining("\n"))); return 1; }
            if (next <= 1 && r.code != 0) return 1;
            if (now != null) System.out.println("FAIL " + now + ": the app ended itself" + (r.code == 124 ? " or took too long" : ""));
        }
        wrong.forEach(System.out::println);
        return 0;
    }

    static List<String> opener(Project p, String main, List<String> args) throws Exception {
        Path cfg = Files.createDirectories(p.out.resolve("look/com/android/tools")), again = Files.createDirectories(p.out.resolve("again"));
        Files.writeString(cfg.resolve("test_config.properties"), "android_resource_apk=" + p.out.resolve("base.apk") + "\nandroid_merged_manifest=" + p.out.resolve("AndroidManifest.xml")
            + "\nandroid_merged_assets=" + p.dir.resolve("assets") + "\nandroid_custom_package=" + p.pack + "\n");
        String cp = String.join(":", again.toString(), p.out.resolve("classes").toString(), p.out.resolve("look").toString(), ROOT.resolve("tool/look").toString(), ROOT.resolve("look") + "/*", JAR.toString());
        List<String> cmd = new ArrayList<>(List.of(java(), "-Xmx2g", "-XX:TieredStopAtLevel=1", "-Djava.awt.headless=true",
            "--add-opens=java.base/java.lang=ALL-UNNAMED", "--add-opens=java.base/java.util=ALL-UNNAMED", "--add-opens=java.base/java.io=ALL-UNNAMED", "--add-opens=java.base/java.net=ALL-UNNAMED",
            "--add-opens=java.base/java.lang.reflect=ALL-UNNAMED", "--add-opens=java.base/java.nio=ALL-UNNAMED", "--add-opens=java.base/jdk.internal.access=ALL-UNNAMED", "--enable-native-access=ALL-UNNAMED",
            "-Drobolectric.offline=true", "-Drobolectric.dependency.dir=" + ROOT.resolve("android-all"), "-Drobolectric.logging=stderr", "-Dlook.pack=" + p.pack, "-Dlook.id=" + p.id, "-Dlook.classes=" + p.out.resolve("classes"), "-Dlook.again=" + again, "-Djava.io.tmpdir=" + drawing(p), "-cp", cp, main));
        cmd.addAll(args);
        return cmd;
    }

    /**
     * What Android draws with (fonts and such, 190 MB) was unpacked once, as
     * the last step of getting the kit. Without this it is written anew for
     * every picture.
     */
    static Path drawing(Project p) throws IOException {
        String name = "robolectric-nativeruntime-assets";
        Path tmp = p.out.resolve("tmp"), to = Files.createDirectories(tmp.resolve(name)), had = ROOT.resolve("drawing").resolve(name);
        if (Files.isDirectory(had)) try (Stream<Path> s = Files.list(had)) { for (Path f : s.filter(x -> Files.isDirectory(x) && !Files.exists(to.resolve(x.getFileName()))).toList()) Files.createSymbolicLink(to.resolve(f.getFileName()), f); }
        return tmp;
    }

    // ---- small helpers ----

    record Ran(int code, String said) {}

    static Ran run(List<String> cmd, Path dir, Map<String, String> env, int seconds) throws Exception {
        ProcessBuilder b = new ProcessBuilder(cmd).directory(dir.toFile()).redirectErrorStream(true).redirectInput(new File("/dev/null"));
        b.environment().putAll(env);
        b.environment().remove("JAVA_TOOL_OPTIONS");
        b.environment().remove("_JAVA_OPTIONS");
        Process p = b.start();
        var text = CompletableFuture.supplyAsync(() -> {
            try { byte[] x = p.getInputStream().readNBytes(4 << 20); p.getInputStream().transferTo(OutputStream.nullOutputStream()); return new String(x, StandardCharsets.UTF_8); }
            catch (IOException e) { return ""; }
        });
        boolean done = p.waitFor(seconds, TimeUnit.SECONDS);
        if (!done) { p.descendants().forEach(ProcessHandle::destroyForcibly); p.destroyForcibly(); p.waitFor(); }
        String said = text.get(20, TimeUnit.SECONDS);
        return done ? new Ran(p.exitValue(), said) : new Ran(124, said + "\nStopped after " + seconds + " seconds.");
    }

    static Path folder(String s) { try { return Path.of(s).toRealPath(); } catch (IOException e) { throw new Wrong("There is no folder " + s); } }

    static String java() { return Path.of(System.getProperty("java.home"), "bin/java").toString(); }

    static String read(Path p) { try { return Files.readString(p); } catch (IOException e) { throw new Wrong(p.getFileName() + ": can't be read as text."); } }

    /** Files under a folder, links left alone, always in the same order. */
    static List<Path> files(Path d, String end) throws IOException {
        if (!Files.isDirectory(d)) return List.of();
        try (Stream<Path> s = Files.walk(d)) { return s.filter(f -> Files.isRegularFile(f, LinkOption.NOFOLLOW_LINKS) && f.toString().endsWith(end)).sorted().toList(); }
    }

    static void clear(Path d) throws IOException {
        if (Files.isSymbolicLink(d)) throw new Wrong(d + " must be a folder, not a link.");
        if (Files.exists(d)) try (Stream<Path> s = Files.walk(d)) { for (Path f : s.sorted(Comparator.reverseOrder()).toList()) Files.delete(f); }
    }

    static Document xml(Path p) {
        try {
            var f = javax.xml.parsers.DocumentBuilderFactory.newInstance();
            f.setNamespaceAware(true);
            f.setFeature("http://apache.org/xml/features/disallow-doctype-decl", true);
            var b = f.newDocumentBuilder();
            b.setErrorHandler(null);
            return b.parse(p.toFile());
        } catch (org.xml.sax.SAXParseException e) { throw new Wrong(p.getFileName() + ":" + e.getLineNumber() + ": " + e.getMessage()); }
        catch (Exception e) { throw new Wrong(p.getFileName() + ": " + e.getMessage()); }
    }

    static List<Element> all(Element top) {
        List<Element> l = new ArrayList<>(List.of(top));
        NodeList n = top.getElementsByTagName("*");
        for (int i = 0; i < n.getLength(); i++) l.add((Element) n.item(i));
        return l;
    }

    static Element first(Element top, String tag) { NodeList n = top.getElementsByTagName(tag); return n.getLength() == 0 ? null : (Element) n.item(0); }

    static String in(String text, String re) { Matcher m = Pattern.compile(re).matcher(text); return m.find() ? m.group(1) : null; }

    static String pick(String... any) { for (String s : any) if (s != null && !s.isBlank()) return s.strip(); return ""; }
}
