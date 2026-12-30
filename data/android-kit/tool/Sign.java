import com.android.apksig.*;
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.security.*;
import java.security.cert.X509Certificate;
import java.util.*;

/**
 * Signs an app. It is apart from everything else in the kit, because it is
 * the one step that sees a key: it runs nothing of the project, writes only
 * OUT.apk, and never says or keeps the password.
 *
 *   sign KEYSTORE ALIAS IN.apk OUT.apk    the password on standard input
 *   sign cert KEYSTORE ALIAS              prints the key's SHA-256; password as above
 *   sign whose APP.apk                    prints the SHA-256 of who signed it
 */
public class Sign {
    public static void main(String[] a) {
        try {
            if (a.length == 2 && a[0].equals("whose")) {
                var r = new ApkVerifier.Builder(new File(a[1])).build().verify();
                if (!r.isVerified()) throw new IllegalStateException(r.getSignerCertificates().isEmpty() ? "This app isn't signed." : "This app's signature isn't valid.");
                System.out.println(sum(r.getSignerCertificates().get(0)));
            } else if (a.length == 3 && a[0].equals("cert")) System.out.println(sum(certs(open(a[1], secret()), a[2]).get(0)));
            else if (a.length == 4) sign(a);
            else throw new IllegalArgumentException("sign KEYSTORE ALIAS IN.apk OUT.apk, sign cert KEYSTORE ALIAS, or sign whose APP.apk");
        } catch (Exception e) {
            boolean pass = false;
            for (Throwable t = e; t != null; t = t.getCause()) pass |= t instanceof UnrecoverableKeyException;
            System.out.println(pass ? "The password doesn't open this key file." : e instanceof NoSuchFileException ? "There is no file " + e.getMessage() : String.valueOf(e.getMessage()));
            System.exit(1);
        }
    }

    static void sign(String[] a) throws Exception {
        char[] pass = secret();
        KeyStore k = open(a[0], pass);
        List<X509Certificate> certs = certs(k, a[1]);
        PrivateKey key = (PrivateKey) k.getKey(a[1], pass);
        Arrays.fill(pass, ' ');
        Path out = Path.of(a[3]).toAbsolutePath(), half = out.resolveSibling(out.getFileName() + ".part");
        try {
            new ApkSigner.Builder(List.of(new ApkSigner.SignerConfig.Builder("CERT", key, certs).build()))
                .setInputApk(new File(a[2])).setOutputApk(half.toFile()).setV1SigningEnabled(false).setV2SigningEnabled(true).setV3SigningEnabled(true).setV4SigningEnabled(false).build().sign();
            var r = new ApkVerifier.Builder(half.toFile()).build().verify();
            if (!r.isVerified()) throw new IllegalStateException("The signed app didn't pass its own check: " + r.getErrors());
            Files.move(half, out, StandardCopyOption.REPLACE_EXISTING);
            System.out.println(sum(certs.get(0)));
        } finally { Files.deleteIfExists(half); }
    }

    static char[] secret() throws IOException {
        String s = new String(System.in.readAllBytes(), StandardCharsets.UTF_8);
        return s.replaceAll("[\r\n]+$", "").toCharArray();
    }

    static KeyStore open(String file, char[] pass) throws Exception {
        KeyStore k = KeyStore.getInstance("PKCS12"); // opens the older JKS kind too
        try (InputStream in = Files.newInputStream(Path.of(file))) { k.load(in, pass); }
        return k;
    }

    static List<X509Certificate> certs(KeyStore k, String alias) throws Exception {
        if (!k.isKeyEntry(alias)) throw new IllegalStateException("This key file has no key called " + alias + ". It has: " + String.join(", ", Collections.list(k.aliases())));
        List<X509Certificate> l = new ArrayList<>();
        for (var c : k.getCertificateChain(alias)) l.add((X509Certificate) c);
        return l;
    }

    /** As signing-cert.sha256 has it: 84:C9:7A:... */
    static String sum(X509Certificate c) throws Exception {
        return HexFormat.ofDelimiter(":").withUpperCase().formatHex(MessageDigest.getInstance("SHA-256").digest(c.getEncoded()));
    }
}
