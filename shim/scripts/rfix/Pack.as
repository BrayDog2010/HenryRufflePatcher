package rfix
{
   import flash.utils.ByteArray;

   // Bound by the patcher (SymbolClass) to a DefineBinaryData tag that holds
   // the user's own subtitle files and imported AIR saves.
   public class Pack extends ByteArray
   {
      public function Pack()
      {
         super();
      }
   }
}
