import java.io.*;
import java.lang.reflect.*;
import java.nio.file.*;
import java.util.*;
import java.util.concurrent.TimeUnit;
import java.util.stream.*;
import org.junit.runner.*;
import org.objectweb.asm.*;

/**
 * Runs many tests on an app in one Java (android try): STEPS.txt PICS FROM
 * [--dark] [--large]. Test 0 only opens the app. Each test starts with
 * nothing kept from the one before, also not in the app's static fields: its
 * classes are written out anew (weave), so that they can be set up again.
 * "open again" does the same in the middle of a test, but gives the app back
 * the files it kept, as a phone does after it closed an app.
 *
 * A Java can't stop code that hangs. So this one then says so and ends, and
 * Kit starts another for the tests that are left.
 */
public class TryMain {
    record Case(String name, List<List<String>> parts) {}
    static volatile Thread main;

    public static void main(String[] a) throws Exception {
        Path steps = Path.of(a[0]), pics = Path.of(a[1]);
        List<Case> all = read(steps);
        weave(Path.of(System.getProperty("look.classes")), Path.of(System.getProperty("look.again")));
        System.setProperty("look.how", Stream.of(a).skip(3).collect(Collectors.joining(" ")));
        int from = Integer.parseInt(a[2]);
        for (int n = from; n < all.size(); n++) {
            Case c = all.get(n);
            LookMain.say("@ " + n + " " + c.name);
            System.out.flush();
            // The first one also starts Android, which is slow on a slow computer.
            Thread watch = watch(c.name, n == from ? 120 : 30);
            String wrong = null;
            Path kept = null;
            System.setProperty("look.allowed", "");
            System.setProperty("look.later", "0");
            for (int k = 0; k < c.parts.size() && wrong == null; k++) {
                boolean last = k == c.parts.size() - 1;
                System.setProperty("look.args", pics.resolve(n + ".png") + "\n--\n" + String.join("\n", c.parts.get(k)));
                System.setProperty("look.had", kept == null ? "" : kept.toString());
                kept = last ? null : Path.of(System.getProperty("look.again")).resolveSibling("kept/" + n + "-" + k);
                System.setProperty("look.keep", kept == null ? "" : kept.toString());
                System.setProperty("look.at", "");
                Result r = new JUnitCore().run(LookMain.Screens.class);
                if (!r.wasSuccessful()) {
                    String at = System.getProperty("look.at");
                    wrong = (at.isEmpty() ? "" : "\"" + at + "\": ") + LookMain.crash(r.getFailures().get(0).getException());
                }
            }
            watch.interrupt();
            LookMain.say(wrong == null ? "PASS " + c.name : "FAIL " + c.name + ": " + (n == 0 ? wrong : wrong.replaceAll("\\s*\n\\s*", " | ")));
            System.out.flush();
            if (n == 0 && wrong != null) System.exit(1);
        }
        System.exit(0);
    }

    static Thread watch(String name, int seconds) {
        Thread t = new Thread(() -> {
            try { TimeUnit.SECONDS.sleep(seconds); } catch (InterruptedException e) { return; }
            String at = Thread.getAllStackTraces().values().stream().map(TryMain::where).filter(Objects::nonNull).findFirst().map(s -> ", busy at " + s).orElse("");
            String step = System.getProperty("look.at", "");
            LookMain.say("FAIL " + name + ": " + (step.isEmpty() ? "" : "\"" + step + "\": ") + "it hung and was stopped after " + seconds + " seconds" + at);
            System.out.flush();
            Runtime.getRuntime().halt(3);
        });
        t.setDaemon(true);
        t.start();
        return t;
    }

    /** The app's own line a thread is at. */
    static String where(StackTraceElement[] s) {
        for (var e : s) if (e.getClassName().startsWith(System.getProperty("look.pack"))) return e.getFileName() + ":" + e.getLineNumber();
        return null;
    }

    static List<Case> read(Path f) throws IOException {
        List<Case> all = new ArrayList<>(List.of(new Case("the app opens", List.of(List.of()))));
        for (String l : Files.readAllLines(f)) {
            l = l.strip();
            if (l.isEmpty()) continue;
            if (l.startsWith("test:")) all.add(new Case(l.substring(5).strip(), new ArrayList<>(List.of(new ArrayList<>()))));
            else if (all.size() == 1) { LookMain.say("The list of steps has to begin with a line \"test: what it checks\", not with \"" + l + "\""); System.exit(1); }
            else {
                var parts = all.get(all.size() - 1).parts;
                if (l.equals("open again")) parts.add(new ArrayList<>()); else parts.get(parts.size() - 1).add(l);
            }
        }
        return all;
    }

    // ---- starting over (this part runs in Robolectric's own copy of this class) ----

    private static final List<Class<?>> set = Collections.synchronizedList(new ArrayList<>());

    /** Called by the app's classes once their static fields are set, so in an order that works again. */
    public static void did(Class<?> c) { set.add(c); }

    /** Sets up every class of the app as if it had just been loaded. */
    static void startOver() throws Exception {
        List<Class<?>> was = List.copyOf(set);
        for (Class<?> c : was) for (Field f : c.getDeclaredFields()) {
            if (!Modifier.isStatic(f.getModifiers()) || Modifier.isFinal(f.getModifiers())) continue;
            f.setAccessible(true);
            f.set(null, Array.get(Array.newInstance(f.getType(), 1), 0));
        }
        for (Class<?> c : was) {
            Method m = c.getDeclaredMethod(SET);
            m.setAccessible(true);
            try { m.invoke(null); } catch (InvocationTargetException e) { throw e.getCause() instanceof Exception x ? x : new RuntimeException(e.getCause()); }
        }
    }

    private static final String SET = "set$again";

    /**
     * The app's classes with the setting up of static fields in a method that
     * can be called again. Enums stay as they are, since Java itself remembers
     * their values, and so do interfaces, whose fields have to be final.
     */
    static void weave(Path from, Path to) throws IOException {
        List<Path> files;
        try (Stream<Path> s = Files.walk(from)) { files = s.filter(f -> f.toString().endsWith(".class")).toList(); }
        for (Path f : files) {
            ClassReader r = new ClassReader(Files.readAllBytes(f));
            Path out = to.resolve(from.relativize(f).toString());
            Files.createDirectories(out.getParent());
            boolean[] has = new boolean[1];
            r.accept(new ClassVisitor(Opcodes.ASM9) {
                @Override public FieldVisitor visitField(int access, String n, String d, String s, Object v) { has[0] |= (access & Opcodes.ACC_STATIC) != 0 && v == null; return null; }
            }, ClassReader.SKIP_CODE);
            boolean leave = (r.getAccess() & (Opcodes.ACC_INTERFACE | Opcodes.ACC_ENUM)) != 0 || !has[0];
            if (leave) { Files.copy(f, out, StandardCopyOption.REPLACE_EXISTING); continue; }
            ClassWriter w = new ClassWriter(0);
            r.accept(new ClassVisitor(Opcodes.ASM9, w) {
                boolean had;
                @Override public FieldVisitor visitField(int access, String n, String d, String s, Object v) {
                    return super.visitField((access & Opcodes.ACC_STATIC) != 0 && v == null ? access & ~Opcodes.ACC_FINAL : access, n, d, s, v);
                }
                @Override public MethodVisitor visitMethod(int access, String n, String d, String s, String[] e) {
                    if (!n.equals("<clinit>")) return super.visitMethod(access, n, d, s, e);
                    had = true;
                    return super.visitMethod(Opcodes.ACC_STATIC | Opcodes.ACC_SYNTHETIC, SET, d, s, e);
                }
                @Override public void visitEnd() {
                    if (!had) {
                        var m = super.visitMethod(Opcodes.ACC_STATIC | Opcodes.ACC_SYNTHETIC, SET, "()V", null, null);
                        m.visitCode(); m.visitInsn(Opcodes.RETURN); m.visitMaxs(0, 0); m.visitEnd();
                    }
                    var m = super.visitMethod(Opcodes.ACC_STATIC, "<clinit>", "()V", null, null);
                    m.visitCode();
                    m.visitMethodInsn(Opcodes.INVOKESTATIC, r.getClassName(), SET, "()V", false);
                    m.visitLdcInsn(org.objectweb.asm.Type.getObjectType(r.getClassName()));
                    m.visitMethodInsn(Opcodes.INVOKESTATIC, "TryMain", "did", "(Ljava/lang/Class;)V", false);
                    m.visitInsn(Opcodes.RETURN);
                    m.visitMaxs(1, 0);
                    m.visitEnd();
                    super.visitEnd();
                }
            }, 0);
            Files.write(out, w.toByteArray());
        }
    }

    /** A folder with all that is in it. */
    static void copy(Path from, Path to) throws IOException {
        try (Stream<Path> s = Files.walk(from)) {
            for (Path f : s.toList()) {
                Path t = to.resolve(from.relativize(f).toString());
                if (Files.isDirectory(f)) Files.createDirectories(t); else Files.copy(f, t, StandardCopyOption.REPLACE_EXISTING);
            }
        }
    }
}
