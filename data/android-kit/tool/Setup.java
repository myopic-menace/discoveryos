import java.io.*;
import java.nio.file.*;
import java.util.*;
import java.util.spi.ToolProvider;
import java.util.stream.*;
import java.util.zip.*;

/**
 * The last step of getting the kit: tells the compiler which of Java's own
 * classes phones have (java.awt, java.net.http and others are only on
 * computers), so an app that would crash on the phone doesn't compile.
 *
 *   java Setup.java KIT
 */
public class Setup {
    public static void main(String[] a) throws Exception {
        Path kit = Path.of(a[0]), work = Files.createTempDirectory("kit"), classes = work.resolve("classes"), to = kit.resolve("system");
        try {
            Set<String> packs = new TreeSet<>();
            try (ZipFile z = new ZipFile(kit.resolve("platform/android.jar").toFile())) {
                for (ZipEntry e : Collections.list(z.entries())) {
                    String n = e.getName();
                    if (!n.endsWith(".class") || !n.matches("(java|javax|dalvik|org/w3c|org/xml|org/json)/.*") || n.startsWith("javax/microedition")) continue;
                    Path f = classes.resolve(n).normalize();
                    if (!f.startsWith(classes)) throw new IOException("a file that points outside: " + n);
                    Files.createDirectories(f.getParent());
                    try (InputStream in = z.getInputStream(e)) { Files.copy(in, f); }
                    packs.add(n.substring(0, n.lastIndexOf('/')).replace('/', '.'));
                }
            }
            // Android's outline leaves these out, but the compiler wants to see them
            // for lambdas, records and joined text; d8 then takes them out again.
            for (String n : List.of("java/lang/invoke/LambdaMetafactory", "java/lang/invoke/StringConcatFactory", "java/lang/invoke/StringConcatException", "java/lang/runtime/ObjectMethods")) {
                Path f = classes.resolve(n + ".class");
                Files.createDirectories(f.getParent());
                Files.copy(Path.of(java.net.URI.create("jrt:/java.base/" + n + ".class")), f, StandardCopyOption.REPLACE_EXISTING);
            }
            packs.add("java.lang.runtime");
            Path mod = work.resolve("module-info.java");
            Files.writeString(mod, "module java.base {\n" + packs.stream().map(p -> "exports " + p + ";\n").collect(Collectors.joining()) + "}\n");
            tool("javac", "--system=none", "--patch-module", "java.base=" + classes, "-d", classes.toString(), mod.toString());
            Files.createDirectories(work.resolve("mods"));
            tool("jmod", "create", "--module-version", System.getProperty("java.version"), "--target-platform", "linux-amd64", "--class-path", classes.toString(), work.resolve("mods/java.base.jmod").toString());
            Path half = kit.resolve("system.part");
            clear(half);
            tool("jlink", "--module-path", work.resolve("mods").toString(), "--add-modules", "java.base", "--output", half.toString(), "--disable-plugin", "system-modules");
            Files.copy(Path.of(System.getProperty("java.home"), "lib/jrt-fs.jar"), half.resolve("lib/jrt-fs.jar"), StandardCopyOption.REPLACE_EXISTING);
            clear(to);
            Files.move(half, to);
        } finally { clear(work); }
    }

    static void tool(String name, String... args) {
        StringWriter said = new StringWriter();
        PrintWriter w = new PrintWriter(said);
        if (ToolProvider.findFirst(name).orElseThrow().run(w, w, args) != 0) throw new IllegalStateException(name + ": " + said);
    }

    static void clear(Path d) throws IOException {
        if (Files.exists(d, LinkOption.NOFOLLOW_LINKS)) try (Stream<Path> s = Files.walk(d)) { for (Path f : s.sorted(Comparator.reverseOrder()).toList()) Files.delete(f); }
    }
}
