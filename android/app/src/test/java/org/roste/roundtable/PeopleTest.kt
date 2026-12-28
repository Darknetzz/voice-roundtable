package org.roste.roundtable

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class PeopleTest {
    @Test
    fun aNameOrTagOpensWhoItNamesAndNobodyElse() {
        val opened = mutableListOf<String>()
        val people = People(listOf(Named("Old Margot", null), Named("Åse 2", null)), opened::add)
        for (name in listOf("Old Margot", "oldmargot", "OLDMARGOT", "åse2")) people.opener(name)!!()
        assertEquals(listOf("Old Margot", "Old Margot", "Old Margot", "Åse 2"), opened)
        for (name in listOf(EVERYONE, "guards", "Me", "")) assertNull(name, people.opener(name))
    }
}
