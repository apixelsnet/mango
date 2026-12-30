package android.icu.text;

public final class RuleBasedCollator extends Collator {
    final com.ibm.icu.text.RuleBasedCollator icu;

    RuleBasedCollator(com.ibm.icu.text.Collator icu) {
        this.icu = (com.ibm.icu.text.RuleBasedCollator) icu;
    }

    public RuleBasedCollator(String rules) throws Exception {
        icu = new com.ibm.icu.text.RuleBasedCollator(rules);
    }

    @Override
    public int compare(String a, String b) {
        return icu.compare(a, b);
    }

    @Override
    public void setStrength(int strength) {
        icu.setStrength(strength);
    }

    @Override
    public int getStrength() {
        return icu.getStrength();
    }

    @Override
    public void setDecomposition(int decomposition) {
        icu.setDecomposition(decomposition);
    }

    @Override
    public int getDecomposition() {
        return icu.getDecomposition();
    }

    public void setCaseLevel(boolean on) {
        icu.setCaseLevel(on);
    }

    public boolean isCaseLevel() {
        return icu.isCaseLevel();
    }

    public void setNumericCollation(boolean on) {
        icu.setNumericCollation(on);
    }

    public boolean getNumericCollation() {
        return icu.getNumericCollation();
    }

    @Override
    public Collator freeze() {
        icu.freeze();
        return this;
    }

    @Override
    public boolean isFrozen() {
        return icu.isFrozen();
    }
}
