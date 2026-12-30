package android.icu.text;

public abstract class Normalizer2 {
    abstract com.ibm.icu.text.Normalizer2 icu();

    private static Normalizer2 of(com.ibm.icu.text.Normalizer2 icu) {
        return new Normalizer2() {
            @Override
            com.ibm.icu.text.Normalizer2 icu() {
                return icu;
            }
        };
    }

    public static Normalizer2 getNFCInstance() {
        return of(com.ibm.icu.text.Normalizer2.getNFCInstance());
    }

    public static Normalizer2 getNFDInstance() {
        return of(com.ibm.icu.text.Normalizer2.getNFDInstance());
    }

    public static Normalizer2 getNFKCInstance() {
        return of(com.ibm.icu.text.Normalizer2.getNFKCInstance());
    }

    public static Normalizer2 getNFKDInstance() {
        return of(com.ibm.icu.text.Normalizer2.getNFKDInstance());
    }

    public static Normalizer2 getNFKCCasefoldInstance() {
        return of(com.ibm.icu.text.Normalizer2.getNFKCCasefoldInstance());
    }

    public String normalize(CharSequence text) {
        return icu().normalize(text);
    }

    public boolean isNormalized(CharSequence text) {
        return icu().isNormalized(text);
    }
}
